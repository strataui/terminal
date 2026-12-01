//! Full-featured Strata Desktop Terminal Emulator (`examples/terminal_app`).
//!
//! Features:
//! - Custom Strata Obsidian / Daylight CSD window frame (draggable titlebar, double-click maximize)
//! - Live OSC `0`/`1`/`2` title sync to both custom headerbar and native OS window title
//! - Multi-tab sessions with auto-hiding tab bar (hidden on 1 tab, visible on 2+ tabs) and OSC 7 CWD inheritance
//! - Slide-down Find bar (`Ctrl+Shift+F`) with scrollback search, match highlighting, case/whole-word toggles
//! - Hamburger popover menu: Zoom strip (`- / 100% / +`), New Window, Full Screen, Read-Only, Advanced submenu, Preferences, Help, About
//! - Right-click context menu (Copy, Paste, Select All, Find, Read-Only, Reset & Clear, New Tab/Window, Preferences)
//! - Separate native Preferences OS window (`strata::open_window`) sharing live `Signal<TerminalAppConfig>`
//! - Atomic JSON config persistence to `~/.config/strata-terminal/config.json`
//!
//! Run from the repository root with:
//! ```sh
//! cargo run --example terminal_app
//! ```

mod chrome;
mod config;
mod preferences_window;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use strata::prelude::*;
use strata::runtime::{launch_with_frame, AppFrameInfo, AppRuntime, FrameOutcome};
use strata_dom::{Attribute, NodeBlueprint, Tag};
use strata_platform::{KeyCode, Modifiers, PlatformEvent, WindowConfig, WindowDecoration, WindowId};
use strata_terminal::prelude::*;

use crate::chrome::{
    render_find_bar, render_header_bar, render_overlays, render_tab_strip, ChromeActions,
    ChromePalette, ChromeState, TabChipInfo,
};
use crate::config::{
    shortcut_matches, NewTabPosition, OpenNewTerminalIn, TerminalAppConfig, TerminalProfileConfig,
};
use crate::preferences_window::open_or_focus_preferences;

const PANE_ID: &str = "strata-terminal-active-pane";
const CARET_BLINK_INTERVAL: Duration = Duration::from_millis(530);
const TOAST_DURATION: Duration = Duration::from_millis(2400);

static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(1);

fn clipboard_read() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        strata_platform::gtk_get_clipboard_text()
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn clipboard_write(text: String) {
    #[cfg(target_os = "linux")]
    {
        strata_platform::gtk_set_clipboard_text(&text);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = text;
    }
}

fn flatten_children<'a>(node: &'a NodeBlueprint, out: &mut Vec<&'a NodeBlueprint>) {
    match node {
        NodeBlueprint::Fragment(children) => {
            for c in children {
                flatten_children(c, out);
            }
        }
        other => out.push(other),
    }
}

fn find_attr_path(root: &NodeBlueprint, attr_key: &str, attr_val: &str) -> Option<Vec<usize>> {
    fn walk(
        node: &NodeBlueprint,
        attr_key: &str,
        attr_val: &str,
        path: &mut Vec<usize>,
    ) -> bool {
        if let NodeBlueprint::Element {
            attributes,
            children,
            ..
        } = node
        {
            let matched = attributes.iter().any(|attr| {
                matches!(
                    attr,
                    Attribute::Property { key, value } if key == attr_key && value == attr_val
                )
            });
            if matched {
                return true;
            }
            let mut flat = Vec::new();
            for c in children {
                flatten_children(c, &mut flat);
            }
            for (idx, child) in flat.into_iter().enumerate() {
                path.push(idx);
                if walk(child, attr_key, attr_val, path) {
                    return true;
                }
                path.pop();
            }
        } else if let NodeBlueprint::Fragment(children) = node {
            let mut flat = Vec::new();
            for c in children {
                flatten_children(c, &mut flat);
            }
            for (idx, child) in flat.into_iter().enumerate() {
                path.push(idx);
                if walk(child, attr_key, attr_val, path) {
                    return true;
                }
                path.pop();
            }
        }
        false
    }

    let mut path = Vec::new();
    if walk(root, attr_key, attr_val, &mut path) {
        Some(path)
    } else {
        None
    }
}

fn focus_terminal_pane(rt: &mut AppRuntime) -> bool {
    if let Some(path) = find_attr_path(&rt.root_blueprint, "data-terminal-pane", PANE_ID) {
        rt.set_focus_path(Some(path))
    } else {
        false
    }
}

fn focus_find_input(rt: &mut AppRuntime) -> bool {
    if let Some(path) = find_attr_path(&rt.root_blueprint, "data-terminal-find-input", "true") {
        rt.set_focus_path(Some(path))
    } else {
        false
    }
}

#[derive(Clone)]
struct TerminalTab {
    id: u64,
    profile_id: String,
    spawn_cwd: String,
    handle: TerminalHandle,
}

impl TerminalTab {
    fn spawn(profile: &TerminalProfileConfig, cwd: &str) -> Self {
        let shell = profile.resolve_shell_profile();
        let opts = PtySpawnOptions {
            cwd: cwd.to_string(),
            cols: 110,
            rows: 32,
            max_scrollback: profile.effective_scrollback(),
            ..PtySpawnOptions::default()
        };
        let handle = match TerminalHandle::spawn_with_options(&shell, &opts) {
            Ok(h) => h,
            Err(err) => {
                eprintln!("[strata-terminal] Failed spawning {}: {err}", shell.program);
                TerminalHandle::unavailable()
            }
        };
        handle.set_scroll_on_keystroke(profile.scroll_on_keystroke);
        handle.set_scroll_on_output(profile.scroll_on_output);
        Self {
            id: NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed),
            profile_id: profile.id.clone(),
            spawn_cwd: cwd.to_string(),
            handle,
        }
    }

    fn display_title(&self, cfg: &TerminalAppConfig) -> String {
        if let Some(t) = self.handle.dynamic_title() {
            let trimmed = t.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
        let prof = cfg.profile_by_id(&self.profile_id);
        let dir = self.handle.cwd().unwrap_or_else(|| self.spawn_cwd.clone());
        let short_dir = shorten_home_path(&dir);
        format!("{} — {short_dir}", prof.name)
    }

    fn current_cwd(&self) -> String {
        self.handle
            .cwd()
            .filter(|p| std::path::Path::new(p).is_dir())
            .unwrap_or_else(|| self.spawn_cwd.clone())
    }
}

fn shorten_home_path(path: &str) -> String {
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if path == home {
                return "~".to_string();
            }
            if let Some(rest) = path.strip_prefix(&home) {
                if rest.starts_with('/') {
                    return format!("~{rest}");
                }
            }
        }
    }
    path.to_string()
}

/// Process-wide coordinator shared across all terminal windows and the Preferences window.
#[derive(Clone)]
struct AppCoordinator {
    config: Signal<TerminalAppConfig>,
    prefs_window: Rc<Cell<Option<WindowId>>>,
    default_cwd: String,
}

impl AppCoordinator {
    fn open_preferences(&self) {
        open_or_focus_preferences(self.config.clone(), Rc::clone(&self.prefs_window));
    }

    fn spawn_secondary_window(&self, cwd: Option<String>, profile_id: Option<String>) {
        let start_cwd = cwd.unwrap_or_else(|| self.default_cwd.clone());
        let state = TerminalWindowState::new(self.clone(), WindowId::PRIMARY, start_cwd, profile_id);
        let win_id_cell = Rc::clone(&state.window_id);

        let root = state.build_root_closure();
        let ev = state.build_event_handler();
        let frame = state.build_frame_hook();

        let cfg = WindowConfig {
            title: "Strata Terminal".to_string(),
            width: 1000,
            height: 620,
            min_width: Some(520),
            min_height: Some(320),
            resizable: true,
            decoration: WindowDecoration::ClientSideDecorations,
            ..WindowConfig::default()
        };

        match strata::open_window(cfg, root, ev, Some(Duration::from_millis(16)), frame, || {}) {
            Ok(id) => {
                win_id_cell.set(id);
                strata::notify_all_windows_dirty();
            }
            Err(err) => {
                eprintln!("[strata-terminal] Failed opening new terminal window: {err}");
            }
        }
    }
}

/// Per-window terminal UI and multi-tab state (reused identically for primary & secondary windows).
#[derive(Clone)]
struct TerminalWindowState {
    coord: AppCoordinator,
    window_id: Rc<Cell<WindowId>>,
    tabs: Rc<RefCell<Vec<TerminalTab>>>,
    active_tab_id: Signal<u64>,
    tab_gen: Signal<u64>,
    zoom_pct: Signal<i32>,
    read_only: Signal<bool>,
    fullscreen: Signal<bool>,
    menu_open: Signal<bool>,
    advanced_open: Signal<bool>,
    profile_picker_open: Signal<bool>,
    find_open: Signal<bool>,
    find_query: Signal<String>,
    find_case: Signal<bool>,
    find_whole_word: Signal<bool>,
    find_active_idx: Signal<Option<usize>>,
    context_menu: Signal<Option<(f64, f64)>>,
    help_open: Signal<bool>,
    about_open: Signal<bool>,
    toast: Signal<Option<(String, Instant)>>,
    window_focused: Signal<bool>,
    caret_visible: Signal<bool>,
    last_blink: Rc<Cell<Instant>>,
    refocus_pending: Rc<Cell<bool>>,
    focus_find_pending: Rc<Cell<bool>>,
    last_os_title: Rc<RefCell<String>>,
    last_synced_cfg: Rc<RefCell<Option<TerminalAppConfig>>>,
}

impl TerminalWindowState {
    fn new(
        coord: AppCoordinator,
        initial_window_id: WindowId,
        cwd: String,
        profile_id: Option<String>,
    ) -> Self {
        let cfg = coord.config.get();
        let prof = profile_id
            .as_deref()
            .map(|id| cfg.profile_by_id(id))
            .unwrap_or_else(|| cfg.default_profile());
        let first_tab = TerminalTab::spawn(prof, &cwd);
        let first_id = first_tab.id;

        Self {
            coord,
            window_id: Rc::new(Cell::new(initial_window_id)),
            tabs: Rc::new(RefCell::new(vec![first_tab])),
            active_tab_id: Signal::new(first_id),
            tab_gen: Signal::new(0),
            zoom_pct: Signal::new(100),
            read_only: Signal::new(false),
            fullscreen: Signal::new(false),
            menu_open: Signal::new(false),
            advanced_open: Signal::new(false),
            profile_picker_open: Signal::new(false),
            find_open: Signal::new(false),
            find_query: Signal::new(String::new()),
            find_case: Signal::new(false),
            find_whole_word: Signal::new(false),
            find_active_idx: Signal::new(None),
            context_menu: Signal::new(None),
            help_open: Signal::new(false),
            about_open: Signal::new(false),
            toast: Signal::new(None),
            window_focused: Signal::new(true),
            caret_visible: Signal::new(true),
            last_blink: Rc::new(Cell::new(Instant::now())),
            refocus_pending: Rc::new(Cell::new(true)),
            focus_find_pending: Rc::new(Cell::new(false)),
            last_os_title: Rc::new(RefCell::new(String::new())),
            last_synced_cfg: Rc::new(RefCell::new(None)),
        }
    }

    fn active_tab(&self) -> Option<TerminalTab> {
        let cur_id = self.active_tab_id.get();
        let tabs = self.tabs.borrow();
        tabs.iter()
            .find(|t| t.id == cur_id)
            .or_else(|| tabs.first())
            .cloned()
    }

    fn dismiss_overlays(&self) {
        if self.menu_open.get() {
            self.menu_open.set(false);
        }
        if self.advanced_open.get() {
            self.advanced_open.set(false);
        }
        if self.profile_picker_open.get() {
            self.profile_picker_open.set(false);
        }
        if self.context_menu.get().is_some() {
            self.context_menu.set(None);
        }
    }

    fn show_toast(&self, msg: impl Into<String>) {
        self.toast.set(Some((msg.into(), Instant::now() + TOAST_DURATION)));
    }

    fn open_new_tab(&self, profile_id: Option<String>, respect_global_new_mode: bool) {
        let cfg = self.coord.config.get();
        let inherited_cwd = self
            .active_tab()
            .map(|t| t.current_cwd())
            .unwrap_or_else(|| self.coord.default_cwd.clone());

        if respect_global_new_mode
            && matches!(cfg.global.open_new_terminals_in, OpenNewTerminalIn::Window)
        {
            self.dismiss_overlays();
            self.coord
                .spawn_secondary_window(Some(inherited_cwd), profile_id);
            return;
        }

        let prof = profile_id
            .as_deref()
            .map(|id| cfg.profile_by_id(id))
            .unwrap_or_else(|| cfg.default_profile());
        let tab = TerminalTab::spawn(prof, &inherited_cwd);
        tab.handle.set_read_only(self.read_only.get());
        let new_id = tab.id;

        {
            let mut list = self.tabs.borrow_mut();
            match cfg.global.new_tab_position {
                NewTabPosition::Last => list.push(tab),
                NewTabPosition::NextToCurrent => {
                    let cur = self.active_tab_id.get();
                    if let Some(pos) = list.iter().position(|t| t.id == cur) {
                        list.insert(pos + 1, tab);
                    } else {
                        list.push(tab);
                    }
                }
            }
        }
        self.active_tab_id.set(new_id);
        self.tab_gen.set(self.tab_gen.get().wrapping_add(1));
        self.dismiss_overlays();
        self.refocus_pending.set(true);
    }

    fn close_tab(&self, tab_id: u64) {
        let mut next_active = None;
        let is_empty = {
            let mut list = self.tabs.borrow_mut();
            if let Some(pos) = list.iter().position(|t| t.id == tab_id) {
                list.remove(pos);
                if self.active_tab_id.get() == tab_id && !list.is_empty() {
                    let idx = pos.min(list.len() - 1);
                    next_active = Some(list[idx].id);
                }
            }
            list.is_empty()
        };
        if is_empty {
            strata::close_window(self.window_id.get());
            return;
        }
        if let Some(nid) = next_active {
            self.active_tab_id.set(nid);
        }
        self.tab_gen.set(self.tab_gen.get().wrapping_add(1));
        self.refocus_pending.set(true);
    }

    fn cycle_tab(&self, delta: isize) {
        let list = self.tabs.borrow();
        if list.len() < 2 {
            return;
        }
        let cur = self.active_tab_id.get();
        let pos = list.iter().position(|t| t.id == cur).unwrap_or(0) as isize;
        let len = list.len() as isize;
        let next = ((pos + delta) % len + len) % len;
        let next_id = list[next as usize].id;
        drop(list);
        self.active_tab_id.set(next_id);
        self.refocus_pending.set(true);
    }

    fn select_tab_index(&self, zero_based: usize) {
        let list = self.tabs.borrow();
        if let Some(tab) = list.get(zero_based) {
            let id = tab.id;
            drop(list);
            self.active_tab_id.set(id);
            self.refocus_pending.set(true);
        }
    }

    fn refresh_find(&self, jump_to_match: bool) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let q = self.find_query.get();
        if !self.find_open.get() || q.is_empty() {
            tab.handle.clear_search_results();
            self.find_active_idx.set(None);
            return;
        }
        let opts = TerminalSearchOptions {
            case_sensitive: self.find_case.get(),
            match_whole_word: self.find_whole_word.get(),
        };
        let matches = tab.handle.search_text(&q, opts);
        if matches.is_empty() {
            tab.handle.set_search_results(Vec::new(), None);
            self.find_active_idx.set(None);
            return;
        }
        let idx = self
            .find_active_idx
            .get()
            .map(|i| i.min(matches.len() - 1))
            .unwrap_or(matches.len() - 1);
        let row = matches[idx].abs_row;
        tab.handle.set_search_results(matches, Some(idx));
        self.find_active_idx.set(Some(idx));
        if jump_to_match {
            tab.handle.scroll_to_abs_row(row);
        }
    }

    fn step_find(&self, forward: bool) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let matches = tab.handle.search_matches();
        if matches.is_empty() {
            self.refresh_find(true);
            return;
        }
        let len = matches.len();
        let cur = self.find_active_idx.get().unwrap_or(0);
        let next = if forward {
            (cur + 1) % len
        } else {
            (cur + len - 1) % len
        };
        let row = matches[next].abs_row;
        tab.handle.set_search_results(matches, Some(next));
        self.find_active_idx.set(Some(next));
        tab.handle.scroll_to_abs_row(row);
    }

    fn open_find(&self) {
        self.dismiss_overlays();
        self.find_open.set(true);
        self.focus_find_pending.set(true);
        self.refresh_find(true);
    }

    fn close_find(&self) {
        self.find_open.set(false);
        if let Some(tab) = self.active_tab() {
            tab.handle.clear_search_results();
        }
        self.find_active_idx.set(None);
        self.refocus_pending.set(true);
    }

    fn adjust_zoom(&self, delta: i32) {
        let next = (self.zoom_pct.get() + delta).clamp(60, 240);
        self.zoom_pct.set(next);
    }

    fn toggle_read_only(&self) {
        let next = !self.read_only.get();
        self.read_only.set(next);
        for tab in self.tabs.borrow().iter() {
            tab.handle.set_read_only(next);
        }
        self.show_toast(if next {
            "Read-Only mode enabled"
        } else {
            "Read-Only mode disabled"
        });
    }

    fn toggle_fullscreen(&self) {
        let fs = strata::toggle_window_fullscreen(self.window_id.get());
        self.fullscreen.set(fs);
        self.dismiss_overlays();
    }

    fn save_contents(&self) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let text = tab.handle.full_scrollback_plain_text();
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!("strata-terminal-{ts}.txt"));
        match std::fs::write(&path, text) {
            Ok(()) => self.show_toast(format!("Saved output to {}", path.display())),
            Err(err) => self.show_toast(format!("Save failed: {err}")),
        }
        self.dismiss_overlays();
        self.refocus_pending.set(true);
    }

    fn sync_live_config_to_tabs(&self, cfg: &TerminalAppConfig) {
        let mut prev = self.last_synced_cfg.borrow_mut();
        if prev.as_ref() == Some(cfg) {
            return;
        }
        *prev = Some(cfg.clone());
        for tab in self.tabs.borrow().iter() {
            let prof = cfg.profile_by_id(&tab.profile_id);
            tab.handle.set_max_scrollback(prof.effective_scrollback());
            tab.handle.set_scroll_on_keystroke(prof.scroll_on_keystroke);
            tab.handle.set_scroll_on_output(prof.scroll_on_output);
        }
    }

    fn build_chrome_actions(&self) -> ChromeActions {
        let s_new_tab = self.clone();
        let s_new_prof = self.clone();
        let s_sel_tab = self.clone();
        let s_cls_tab = self.clone();
        let s_picker = self.clone();
        let s_find_tog = self.clone();
        let s_find_cls = self.clone();
        let s_find_q = self.clone();
        let s_find_prev = self.clone();
        let s_find_next = self.clone();
        let s_find_case = self.clone();
        let s_find_word = self.clone();
        let s_menu = self.clone();
        let s_adv = self.clone();
        let s_dismiss = self.clone();
        let s_zout = self.clone();
        let s_zrst = self.clone();
        let s_zin = self.clone();
        let s_newwin = self.clone();
        let s_fs = self.clone();
        let s_ro = self.clone();
        let s_soft = self.clone();
        let s_hard = self.clone();
        let s_copy = self.clone();
        let s_copy_all = self.clone();
        let s_paste = self.clone();
        let s_sel_all = self.clone();
        let s_save = self.clone();
        let s_prefs = self.clone();
        let s_help = self.clone();
        let s_about = self.clone();
        let s_close_mod = self.clone();

        ChromeActions {
            on_new_tab_default: Rc::new(move || s_new_tab.open_new_tab(None, true)),
            on_new_tab_profile: Rc::new(move |pid| s_new_prof.open_new_tab(Some(pid), false)),
            on_select_tab: Rc::new(move |id| {
                s_sel_tab.active_tab_id.set(id);
                s_sel_tab.dismiss_overlays();
                s_sel_tab.refocus_pending.set(true);
            }),
            on_close_tab: Rc::new(move |id| s_cls_tab.close_tab(id)),
            on_toggle_profile_picker: Rc::new(move || {
                let next = !s_picker.profile_picker_open.get();
                s_picker.dismiss_overlays();
                s_picker.profile_picker_open.set(next);
            }),
            on_toggle_find: Rc::new(move || {
                if s_find_tog.find_open.get() {
                    s_find_tog.close_find();
                } else {
                    s_find_tog.open_find();
                }
            }),
            on_close_find: Rc::new(move || s_find_cls.close_find()),
            on_find_query_change: Rc::new(move |q| {
                s_find_q.find_query.set(q);
                s_find_q.find_active_idx.set(None);
                s_find_q.refresh_find(true);
            }),
            on_find_prev: Rc::new(move || s_find_prev.step_find(false)),
            on_find_next: Rc::new(move || s_find_next.step_find(true)),
            on_toggle_find_case: Rc::new(move || {
                s_find_case.find_case.set(!s_find_case.find_case.get());
                s_find_case.refresh_find(true);
            }),
            on_toggle_find_whole_word: Rc::new(move || {
                s_find_word
                    .find_whole_word
                    .set(!s_find_word.find_whole_word.get());
                s_find_word.refresh_find(true);
            }),
            on_toggle_menu: Rc::new(move || {
                let next = !s_menu.menu_open.get();
                s_menu.dismiss_overlays();
                s_menu.menu_open.set(next);
            }),
            on_toggle_advanced: Rc::new(move || {
                s_adv.advanced_open.set(!s_adv.advanced_open.get());
            }),
            on_dismiss_overlays: Rc::new(move || {
                s_dismiss.dismiss_overlays();
                s_dismiss.refocus_pending.set(true);
            }),
            on_zoom_out: Rc::new(move || s_zout.adjust_zoom(-10)),
            on_zoom_reset: Rc::new(move || s_zrst.zoom_pct.set(100)),
            on_zoom_in: Rc::new(move || s_zin.adjust_zoom(10)),
            on_new_window: Rc::new(move || {
                let cwd = s_newwin.active_tab().map(|t| t.current_cwd());
                s_newwin.dismiss_overlays();
                s_newwin.coord.spawn_secondary_window(cwd, None);
            }),
            on_toggle_fullscreen: Rc::new(move || s_fs.toggle_fullscreen()),
            on_toggle_read_only: Rc::new(move || s_ro.toggle_read_only()),
            on_soft_reset: Rc::new(move || {
                if let Some(t) = s_soft.active_tab() {
                    t.handle.soft_reset();
                    s_soft.show_toast("Terminal soft reset (DECSTR)");
                }
                s_soft.dismiss_overlays();
                s_soft.refocus_pending.set(true);
            }),
            on_reset_and_clear: Rc::new(move || {
                if let Some(t) = s_hard.active_tab() {
                    t.handle.hard_reset();
                    t.handle.write_bytes(&[0x0c]);
                    s_hard.show_toast("Terminal reset and cleared");
                }
                s_hard.dismiss_overlays();
                s_hard.refocus_pending.set(true);
            }),
            on_copy_selection_or_visible: Rc::new(move || {
                if let Some(t) = s_copy.active_tab() {
                    let txt = t
                        .handle
                        .selected_text()
                        .unwrap_or_else(|| t.handle.visible_plain_text());
                    clipboard_write(txt);
                    s_copy.show_toast("Copied to clipboard");
                }
                s_copy.dismiss_overlays();
                s_copy.refocus_pending.set(true);
            }),
            on_copy_all: Rc::new(move || {
                if let Some(t) = s_copy_all.active_tab() {
                    clipboard_write(t.handle.full_scrollback_plain_text());
                    s_copy_all.show_toast("Copied full scrollback to clipboard");
                }
                s_copy_all.dismiss_overlays();
                s_copy_all.refocus_pending.set(true);
            }),
            on_paste: Rc::new(move || {
                if let Some(t) = s_paste.active_tab() {
                    if let Some(clip) = clipboard_read() {
                        t.handle.paste_text(&clip);
                    }
                }
                s_paste.dismiss_overlays();
                s_paste.refocus_pending.set(true);
            }),
            on_select_all: Rc::new(move || {
                if let Some(t) = s_sel_all.active_tab() {
                    t.handle.select_all();
                }
                s_sel_all.dismiss_overlays();
                s_sel_all.refocus_pending.set(true);
            }),
            on_save_contents: Rc::new(move || s_save.save_contents()),
            on_open_preferences: Rc::new(move || {
                s_prefs.dismiss_overlays();
                s_prefs.coord.open_preferences();
            }),
            on_open_help: Rc::new(move || {
                s_help.dismiss_overlays();
                s_help.about_open.set(false);
                s_help.help_open.set(true);
            }),
            on_open_about: Rc::new(move || {
                s_about.dismiss_overlays();
                s_about.help_open.set(false);
                s_about.about_open.set(true);
            }),
            on_close_modals: Rc::new(move || {
                s_close_mod.help_open.set(false);
                s_close_mod.about_open.set(false);
                s_close_mod.refocus_pending.set(true);
            }),
        }
    }

    fn build_root_closure(&self) -> impl FnMut() -> View + 'static {
        let state = self.clone();
        let actions = self.build_chrome_actions();

        move || -> View {
            let cfg = state.coord.config.get();
            state.sync_live_config_to_tabs(&cfg);
            let _gen = state.tab_gen.get();
            let active_id = state.active_tab_id.get();
            let zoom_pct = state.zoom_pct.get();
            let is_ro = state.read_only.get();
            let is_fs = state.fullscreen.get();
            let menu_open = state.menu_open.get();
            let advanced_open = state.advanced_open.get();
            let picker_open = state.profile_picker_open.get();
            let find_open = state.find_open.get();
            let find_query = state.find_query.get();
            let find_case = state.find_case.get();
            let find_whole = state.find_whole_word.get();
            let find_active = state.find_active_idx.get();
            let ctx_menu = state.context_menu.get();
            let help_open = state.help_open.get();
            let about_open = state.about_open.get();
            let toast_text = state.toast.get().and_then(|(msg, until)| {
                if Instant::now() < until {
                    Some(msg)
                } else {
                    None
                }
            });
            let is_focused = state.window_focused.get();
            let show_caret = state.caret_visible.get();
            let win_id = state.window_id.get();

            let (active_tab, tab_chips) = {
                let list = state.tabs.borrow();
                let mut chips = Vec::with_capacity(list.len());
                let mut active = None;
                for t in list.iter() {
                    let _r = t.handle.revision();
                    let is_act = t.id == active_id;
                    if is_act {
                        active = Some(t.clone());
                    }
                    chips.push(TabChipInfo {
                        id: t.id,
                        title: t.display_title(&cfg),
                        alive: t.handle.is_alive(),
                        active: is_act,
                    });
                }
                if active.is_none() {
                    active = list.first().cloned();
                }
                (active, chips)
            };

            let active_tab = active_tab.unwrap_or_else(|| {
                TerminalTab::spawn(cfg.default_profile(), &state.coord.default_cwd)
            });
            let prof = cfg.profile_by_id(&active_tab.profile_id);
            let theme = prof.resolve_theme(cfg.global.theme_variant);

            let snap = active_tab.handle.snapshot();
            let dims = snap
                .as_ref()
                .map(|s| format!("{}×{}", s.cols, s.rows))
                .unwrap_or_else(|| "—".to_string());
            let live_title = active_tab.display_title(&cfg);
            let match_count = active_tab.handle.search_matches().len();

            // Sync native OS title whenever live OSC title changes.
            {
                let mut prev = state.last_os_title.borrow_mut();
                if *prev != live_title {
                    *prev = live_title.clone();
                    strata::set_window_title(win_id, &live_title);
                }
            }

            let zoom_scale = (zoom_pct as f32) / 100.0;
            let eff_font = (prof.font_size * zoom_scale).clamp(8.0, 42.0);
            let eff_lh = (eff_font * prof.line_height_scale).max(eff_font + 3.0);

            let s_focus = state.clone();
            let s_ctx = state.clone();
            let s_title_os = state.clone();
            let opts = TerminalOptions {
                pane_id: PANE_ID.to_string(),
                font_family: Some(prof.font_family.clone()),
                font_size: eff_font,
                line_height: eff_lh,
                cursor_style: prof.cursor_shape.to_widget_style(),
                caret_visible: if prof.cursor_blink { show_caret } else { true },
                focused: is_focused && !find_open && !help_open && !about_open,
                auto_resize: true,
                show_header: false,
                read_only: is_ro,
                show_scrollbar: cfg.global.show_scrollbar,
                scroll_on_keystroke: prof.scroll_on_keystroke,
                scroll_on_output: prof.scroll_on_output,
                visual_bell: prof.visual_bell,
                theme: Some(theme),
                on_focus: Some(Rc::new(move || {
                    s_focus.dismiss_overlays();
                    s_focus.caret_visible.set(true);
                    s_focus.last_blink.set(Instant::now());
                    s_focus.refocus_pending.set(false);
                })),
                on_title_change: Some(Rc::new(move |new_title| {
                    let wid = s_title_os.window_id.get();
                    strata::set_window_title(wid, &new_title);
                })),
                on_copy: Some(Rc::new(clipboard_write)),
                on_paste_request: Some(Rc::new(clipboard_read)),
                on_context_menu: Some(Rc::new(move |cx, cy| {
                    s_ctx.dismiss_overlays();
                    s_ctx.context_menu.set(Some((cx, cy)));
                })),
                ..TerminalOptions::default()
            };

            let chrome_state = ChromeState {
                window_id: win_id,
                config: &cfg,
                title: live_title,
                dims,
                tabs: tab_chips,
                zoom_pct,
                read_only: is_ro,
                fullscreen: is_fs,
                menu_open,
                advanced_open,
                profile_picker_open: picker_open,
                find_open,
                find_query,
                find_case_sensitive: find_case,
                find_whole_word: find_whole,
                find_match_count: match_count,
                find_active_idx: find_active,
                context_menu: ctx_menu,
                help_open,
                about_open,
                toast_text,
            };

            let pal = ChromePalette::from_config(&cfg);
            let mut root_children = Vec::with_capacity(6);
            root_children.push(render_header_bar(&chrome_state, &actions));
            if let Some(tab_strip) = render_tab_strip(&chrome_state, &actions) {
                root_children.push(tab_strip);
            }
            if let Some(find_bar) = render_find_bar(&chrome_state, &actions) {
                root_children.push(find_bar);
            }
            root_children.push(NodeBlueprint::element(
                Tag::Div,
                vec!["flex-1 min-h-0 flex flex-col overflow-hidden".to_string()],
                vec![],
                vec![render_terminal_widget(&active_tab.handle, &opts)],
            ));
            root_children.extend(render_overlays(&chrome_state, &actions));

            View {
                root: NodeBlueprint::element(
                    Tag::Div,
                    vec!["w-full h-full flex flex-col overflow-hidden relative".to_string()],
                    vec![Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; color: {}; border: 1px solid {};",
                            pal.window_bg, pal.fg, pal.border_strong
                        ),
                    )],
                    root_children,
                ),
            }
        }
    }

    fn build_event_handler(
        &self,
    ) -> impl FnMut(&PlatformEvent, &mut AppRuntime) -> bool + 'static {
        let state = self.clone();
        move |event: &PlatformEvent, rt: &mut AppRuntime| -> bool {
            match event {
                PlatformEvent::WindowFocused(focused) => {
                    state.window_focused.set(*focused);
                    if *focused {
                        state.caret_visible.set(true);
                        state.last_blink.set(Instant::now());
                        if !state.find_open.get() {
                            let _ = focus_terminal_pane(rt);
                        }
                    }
                    true
                }
                PlatformEvent::KeyDown { key, modifiers } => {
                    let cfg = state.coord.config.get();
                    let sc = &cfg.shortcuts;

                    // Escape dismisses popovers/modals/Find bar
                    if *key == KeyCode::Escape {
                        if state.help_open.get() || state.about_open.get() {
                            state.help_open.set(false);
                            state.about_open.set(false);
                            state.refocus_pending.set(true);
                            return true;
                        }
                        if state.menu_open.get()
                            || state.profile_picker_open.get()
                            || state.context_menu.get().is_some()
                        {
                            state.dismiss_overlays();
                            state.refocus_pending.set(true);
                            return true;
                        }
                        if state.find_open.get() {
                            state.close_find();
                            return true;
                        }
                    }

                    // F10 menu accelerator
                    if cfg.global.enable_menu_accelerator
                        && *key == KeyCode::F10
                        && *modifiers == Modifiers::default()
                    {
                        let next = !state.menu_open.get();
                        state.dismiss_overlays();
                        state.menu_open.set(next);
                        return true;
                    }

                    // Configurable app shortcuts
                    if shortcut_matches(&sc.new_tab, *key, *modifiers) {
                        state.open_new_tab(None, false);
                        return true;
                    }
                    if shortcut_matches(&sc.new_window, *key, *modifiers) {
                        let cwd = state.active_tab().map(|t| t.current_cwd());
                        state.dismiss_overlays();
                        state.coord.spawn_secondary_window(cwd, None);
                        return true;
                    }
                    if shortcut_matches(&sc.close_tab, *key, *modifiers) {
                        let id = state.active_tab_id.get();
                        state.close_tab(id);
                        return true;
                    }
                    if shortcut_matches(&sc.find, *key, *modifiers) {
                        if state.find_open.get() {
                            state.focus_find_pending.set(true);
                        } else {
                            state.open_find();
                        }
                        return true;
                    }
                    if shortcut_matches(&sc.zoom_in, *key, *modifiers) {
                        state.adjust_zoom(10);
                        return true;
                    }
                    if shortcut_matches(&sc.zoom_out, *key, *modifiers) {
                        state.adjust_zoom(-10);
                        return true;
                    }
                    if shortcut_matches(&sc.zoom_reset, *key, *modifiers) {
                        state.zoom_pct.set(100);
                        return true;
                    }
                    if shortcut_matches(&sc.fullscreen, *key, *modifiers) {
                        state.toggle_fullscreen();
                        return true;
                    }
                    if shortcut_matches(&sc.preferences, *key, *modifiers) {
                        state.dismiss_overlays();
                        state.coord.open_preferences();
                        return true;
                    }
                    if shortcut_matches(&sc.reset_and_clear, *key, *modifiers) {
                        if let Some(t) = state.active_tab() {
                            t.handle.hard_reset();
                            t.handle.write_bytes(&[0x0c]);
                        }
                        return true;
                    }

                    // Tab cycling: Ctrl+Tab / Ctrl+Shift+Tab
                    if modifiers.ctrl && !modifiers.alt && !modifiers.meta && *key == KeyCode::Tab {
                        state.cycle_tab(if modifiers.shift { -1 } else { 1 });
                        return true;
                    }
                    // Direct tab switching: Alt+1..9
                    if modifiers.alt && !modifiers.ctrl && !modifiers.shift && !modifiers.meta {
                        let idx = match key {
                            KeyCode::Digit1 => Some(0),
                            KeyCode::Digit2 => Some(1),
                            KeyCode::Digit3 => Some(2),
                            KeyCode::Digit4 => Some(3),
                            KeyCode::Digit5 => Some(4),
                            KeyCode::Digit6 => Some(5),
                            KeyCode::Digit7 => Some(6),
                            KeyCode::Digit8 => Some(7),
                            KeyCode::Digit9 => Some(8),
                            _ => None,
                        };
                        if let Some(i) = idx {
                            state.select_tab_index(i);
                            return true;
                        }
                    }

                    // While Find bar or modal is open, let input handle normal keystrokes.
                    if state.find_open.get() || state.help_open.get() || state.about_open.get() {
                        return false;
                    }

                    if rt.current_focus_path.is_none() && rt.active_focus.is_none() {
                        let _ = focus_terminal_pane(rt);
                    }
                    state.caret_visible.set(true);
                    state.last_blink.set(Instant::now());
                    false
                }
                PlatformEvent::ReceivedCharacter(_) | PlatformEvent::ImeCommit(_) => {
                    if state.find_open.get() || state.help_open.get() || state.about_open.get() {
                        return false;
                    }
                    if rt.current_focus_path.is_none() && rt.active_focus.is_none() {
                        let _ = focus_terminal_pane(rt);
                    }
                    state.caret_visible.set(true);
                    state.last_blink.set(Instant::now());
                    false
                }
                _ => false,
            }
        }
    }

    fn build_frame_hook(&self) -> impl FnMut(AppFrameInfo, &mut AppRuntime) -> FrameOutcome + 'static {
        let state = self.clone();
        move |_info: AppFrameInfo, rt: &mut AppRuntime| -> FrameOutcome {
            let mut dirty = false;

            if state.focus_find_pending.replace(false) {
                if focus_find_input(rt) {
                    dirty = true;
                }
            } else if state.refocus_pending.replace(false)
                && !state.find_open.get()
                && focus_terminal_pane(rt)
            {
                dirty = true;
            }

            // Expire transient toast banner
            if let Some((_, until)) = state.toast.get() {
                if Instant::now() >= until {
                    state.toast.set(None);
                    dirty = true;
                }
            }

            // Poll all live tabs in this window so background tabs update titles/exit states cleanly
            let mut any_output = false;
            for tab in state.tabs.borrow().iter() {
                if tab.handle.poll() {
                    any_output = true;
                }
            }
            if any_output {
                state.caret_visible.set(true);
                state.last_blink.set(Instant::now());
                if state.find_open.get() && !state.find_query.get().is_empty() {
                    state.refresh_find(false);
                }
                dirty = true;
            } else if state.window_focused.get()
                && state.last_blink.get().elapsed() >= CARET_BLINK_INTERVAL
            {
                state.last_blink.set(Instant::now());
                state.caret_visible.set(!state.caret_visible.get());
                dirty = true;
            }

            if dirty {
                FrameOutcome::Dirty
            } else {
                FrameOutcome::Unchanged
            }
        }
    }
}

fn main() -> Result<(), String> {
    let cwd = std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| ".".to_string());

    let loaded_config = TerminalAppConfig::load();
    let coord = AppCoordinator {
        config: Signal::new(loaded_config),
        prefs_window: Rc::new(Cell::new(None)),
        default_cwd: cwd.clone(),
    };

    let primary = TerminalWindowState::new(coord, WindowId::PRIMARY, cwd, None);
    let root = primary.build_root_closure();
    let event_handler = primary.build_event_handler();
    let on_frame = primary.build_frame_hook();

    let config = WindowConfig {
        title: "Strata Terminal".to_string(),
        width: 1020,
        height: 640,
        min_width: Some(520),
        min_height: Some(320),
        resizable: true,
        decoration: WindowDecoration::ClientSideDecorations,
        ..WindowConfig::default()
    };

    launch_with_frame(
        root,
        config,
        event_handler,
        Some(Duration::from_millis(16)),
        on_frame,
    )
}
