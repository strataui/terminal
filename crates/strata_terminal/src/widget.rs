//! Drop-in interactive `<TerminalWidget>` Strata UI component, reactive [`TerminalHandle`],
//! and [`use_terminal`] hook.
//!
//! Features:
//! - Semantic `data-terminal-pane` / `data-terminal-focused` / `data-terminal-cursor` attributes
//! - Automatic `ResizeObserver` (`EventType::Resize`) grid sizing (`TIOCSWINSZ`)
//! - Live OSC title sync (`on_title_change`) + optional built-in header (`show_header`)
//! - Mouse drag, double-click word, and triple-click line selection + scrollback search highlights
//! - Interactive proportional scrollbar, read-only guard, and visual bell flash
//! - Full keyboard, readline meta/ctrl chords, IME commit, scrollback wheel, and clipboard hooks
//! - `--strata-terminal-*` CSS custom property theming with customizable 16-color ANSI palette

#![allow(non_snake_case)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use strata_dom::{use_ref, Attribute, Event, EventType, NodeBlueprint, Signal, Tag, View};
use strata_macro::component;

use crate::emulator::{
    TerminalGridPos, TerminalSearchMatch, TerminalSearchOptions, TerminalSelection,
    TerminalSnapshot, TerminalSpanRun,
};
use crate::keymap::dom_key_to_pty_bytes;
use crate::profile::TerminalProfile;
use crate::pty::{PtySpawnOptions, PtyTerminal};
use crate::theme::TerminalTheme;

const HEADER_BAR_HEIGHT_PX: f32 = 28.0;

/// Visual geometry of the active terminal cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerminalCursorStyle {
    #[default]
    Block,
    Line,
    Underline,
}

/// Visual and behavioral configuration for [`TerminalWidget`] and [`render_terminal_widget`].
#[derive(Clone)]
pub struct TerminalOptions {
    /// Semantic identifier exposed on `data-terminal-pane`.
    pub pane_id: String,
    /// Optional explicit CSS `font-family` for terminal rows (defaults to monospace utility font).
    pub font_family: Option<String>,
    /// Monospace font size in logical pixels (default `13.0`).
    pub font_size: f32,
    /// Line height in logical pixels (default `18.0`).
    pub line_height: f32,
    /// Approximate monospace advance width ratio relative to `font_size` for auto-grid sizing (default `0.60`).
    pub char_width_ratio: f32,
    /// Cursor geometry (`Block`, `Line`, or `Underline`).
    pub cursor_style: TerminalCursorStyle,
    /// Controls cursor blink visibility (`true` = visible, `false` = blink-off phase).
    pub caret_visible: bool,
    /// Whether this terminal pane currently has keyboard focus.
    pub focused: bool,
    /// Automatically resize the PTY grid `(cols, rows)` from laid-out pixel bounds via `EventType::Resize`.
    pub auto_resize: bool,
    /// Horizontal inner padding in logical pixels used for auto-resize calculations (default `24.0` total).
    pub horizontal_padding: f32,
    /// Vertical inner padding in logical pixels used for auto-resize calculations (default `12.0` total).
    pub vertical_padding: f32,
    /// When `true`, renders a built-in compact header displaying live OSC title, dims, and alive status.
    pub show_header: bool,
    /// When `true`, blocks keyboard & paste writes while preserving scrolling, selection, search, and copy.
    pub read_only: bool,
    /// When `true` (default), renders an interactive proportional scrollbar when scrollback exists.
    pub show_scrollbar: bool,
    /// When `true` (default), typing snaps the viewport back to the live bottom.
    pub scroll_on_keystroke: bool,
    /// When `true`, incoming PTY output snaps the viewport back to the live bottom (default `false`).
    pub scroll_on_output: bool,
    /// When `true` (default), briefly highlights the terminal border when `BEL` (`0x07`) is received.
    pub visual_bell: bool,
    /// Optional explicit theme override; defaults to [`TerminalTheme::dark()`] (`--strata-terminal-*` CSS tokens).
    pub theme: Option<TerminalTheme>,
    /// Extra utility classes appended to the terminal pane root element.
    pub class: String,
    /// Invoked when the user clicks/focuses this terminal pane.
    pub on_focus: Option<Rc<dyn Fn()>>,
    /// Invoked whenever the terminal's live OSC `0`/`2` title changes.
    pub on_title_change: Option<Rc<dyn Fn(String)>>,
    /// Invoked when the user copies selected or visible terminal text (`Ctrl+Shift+C`).
    pub on_copy: Option<Rc<dyn Fn(String)>>,
    /// Invoked on `Ctrl+Shift+V` or right-click (when `on_context_menu` is unset) to fetch clipboard text.
    pub on_paste_request: Option<Rc<dyn Fn() -> Option<String>>>,
    /// Optional right-click hook receiving `(client_x, client_y)` for app context menus.
    pub on_context_menu: Option<Rc<dyn Fn(f64, f64)>>,
}

impl std::fmt::Debug for TerminalOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalOptions")
            .field("pane_id", &self.pane_id)
            .field("font_family", &self.font_family)
            .field("font_size", &self.font_size)
            .field("line_height", &self.line_height)
            .field("char_width_ratio", &self.char_width_ratio)
            .field("cursor_style", &self.cursor_style)
            .field("caret_visible", &self.caret_visible)
            .field("focused", &self.focused)
            .field("auto_resize", &self.auto_resize)
            .field("show_header", &self.show_header)
            .field("read_only", &self.read_only)
            .field("show_scrollbar", &self.show_scrollbar)
            .field("scroll_on_keystroke", &self.scroll_on_keystroke)
            .field("scroll_on_output", &self.scroll_on_output)
            .field("visual_bell", &self.visual_bell)
            .field("theme", &self.theme)
            .field("class", &self.class)
            .field("on_focus", &self.on_focus.as_ref().map(|_| "<callback>"))
            .field(
                "on_title_change",
                &self.on_title_change.as_ref().map(|_| "<callback>"),
            )
            .field("on_copy", &self.on_copy.as_ref().map(|_| "<callback>"))
            .field(
                "on_paste_request",
                &self.on_paste_request.as_ref().map(|_| "<callback>"),
            )
            .field(
                "on_context_menu",
                &self.on_context_menu.as_ref().map(|_| "<callback>"),
            )
            .finish()
    }
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self {
            pane_id: "terminal-0".to_string(),
            font_family: None,
            font_size: 13.0,
            line_height: 18.0,
            char_width_ratio: 0.60,
            cursor_style: TerminalCursorStyle::Block,
            caret_visible: true,
            focused: true,
            auto_resize: true,
            horizontal_padding: 24.0,
            vertical_padding: 12.0,
            show_header: false,
            read_only: false,
            show_scrollbar: true,
            scroll_on_keystroke: true,
            scroll_on_output: false,
            visual_bell: true,
            theme: None,
            class: String::new(),
            on_focus: None,
            on_title_change: None,
            on_copy: None,
            on_paste_request: None,
            on_context_menu: None,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ClickTracker {
    at: Option<Instant>,
    abs_row: usize,
    col: usize,
    count: u8,
}

/// Reactive UI handle wrapping a live [`PtyTerminal`] alongside fine-grained reactive signals.
///
/// Call [`TerminalHandle::poll`] from your application's `on_frame` hook (or periodic timer)
/// to detect asynchronous PTY output from the background reader thread and notify Strata UI.
#[derive(Clone)]
pub struct TerminalHandle {
    pty: Option<Arc<PtyTerminal>>,
    revision: Signal<u64>,
    last_polled_rev: Rc<Cell<u64>>,
    focused: Signal<bool>,
    read_only_sig: Signal<bool>,
    selection: Signal<Option<TerminalSelection>>,
    search_matches: Signal<Vec<TerminalSearchMatch>>,
    active_search_match: Signal<Option<usize>>,
    dragging_anchor: Rc<Cell<Option<TerminalGridPos>>>,
    click_tracker: Rc<Cell<ClickTracker>>,
    last_reported_title: Rc<RefCell<Option<String>>>,
    last_bell_seen: Rc<Cell<u64>>,
    bell_flash_until: Rc<Cell<Option<Instant>>>,
    viewport_px: Rc<Cell<(f32, f32)>>,
}

impl std::fmt::Debug for TerminalHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalHandle")
            .field("has_pty", &self.pty.is_some())
            .field("alive", &self.is_alive())
            .field("revision", &self.revision.get())
            .field("focused", &self.focused.get())
            .field("read_only", &self.is_read_only())
            .finish()
    }
}

impl TerminalHandle {
    /// Spawns a live PTY shell session wrapped in a reactive handle.
    pub fn spawn(profile: &TerminalProfile, cwd: &str, cols: u16, rows: u16) -> Result<Self, String> {
        let pty = Arc::new(PtyTerminal::spawn(profile, cwd, cols, rows)?);
        Ok(Self::from_pty(pty))
    }

    /// Spawns a live PTY shell session with custom [`PtySpawnOptions`].
    pub fn spawn_with_options(
        profile: &TerminalProfile,
        options: &PtySpawnOptions,
    ) -> Result<Self, String> {
        let pty = Arc::new(PtyTerminal::spawn_with_options(profile, options)?);
        Ok(Self::from_pty(pty))
    }

    /// Wraps an already-constructed `Arc<PtyTerminal>` into a reactive handle.
    pub fn from_pty(pty: Arc<PtyTerminal>) -> Self {
        let rev = pty.revision();
        let ro = pty.is_read_only();
        let bell = pty.bell_count();
        Self {
            pty: Some(pty),
            revision: Signal::new(rev),
            last_polled_rev: Rc::new(Cell::new(rev)),
            focused: Signal::new(true),
            read_only_sig: Signal::new(ro),
            selection: Signal::new(None),
            search_matches: Signal::new(Vec::new()),
            active_search_match: Signal::new(None),
            dragging_anchor: Rc::new(Cell::new(None)),
            click_tracker: Rc::new(Cell::new(ClickTracker::default())),
            last_reported_title: Rc::new(RefCell::new(None)),
            last_bell_seen: Rc::new(Cell::new(bell)),
            bell_flash_until: Rc::new(Cell::new(None)),
            viewport_px: Rc::new(Cell::new((640.0, 360.0))),
        }
    }

    /// Creates a deterministic headless handle (no OS subprocess) ideal for log panes and tests.
    pub fn new_headless(cols: u16, rows: u16, local_echo: bool) -> Self {
        Self::from_pty(Arc::new(PtyTerminal::new_headless(cols, rows, local_echo)))
    }

    /// Creates an empty/unavailable handle (renders a clean fallback status message).
    pub fn unavailable() -> Self {
        Self {
            pty: None,
            revision: Signal::new(0),
            last_polled_rev: Rc::new(Cell::new(0)),
            focused: Signal::new(false),
            read_only_sig: Signal::new(false),
            selection: Signal::new(None),
            search_matches: Signal::new(Vec::new()),
            active_search_match: Signal::new(None),
            dragging_anchor: Rc::new(Cell::new(None)),
            click_tracker: Rc::new(Cell::new(ClickTracker::default())),
            last_reported_title: Rc::new(RefCell::new(None)),
            last_bell_seen: Rc::new(Cell::new(0)),
            bell_flash_until: Rc::new(Cell::new(None)),
            viewport_px: Rc::new(Cell::new((640.0, 360.0))),
        }
    }

    /// Returns a reference to the underlying [`PtyTerminal`], if available.
    pub fn pty(&self) -> Option<&Arc<PtyTerminal>> {
        self.pty.as_ref()
    }

    /// Checks whether the background PTY reader thread produced new output since the last poll.
    ///
    /// Returns `true` and bumps the internal reactive signal when output changed (or when a
    /// visual-bell flash expires).
    pub fn poll(&self) -> bool {
        let mut changed = false;
        if let Some(ref pty) = self.pty {
            let rev = pty.revision();
            if rev != self.last_polled_rev.get() {
                self.last_polled_rev.set(rev);
                self.revision.set(rev);
                changed = true;
            }
        }
        if let Some(until) = self.bell_flash_until.get() {
            if Instant::now() >= until {
                self.bell_flash_until.set(None);
                self.notify();
                changed = true;
            }
        }
        changed
    }

    /// Forces a reactive UI re-render of this terminal widget.
    pub fn notify(&self) {
        let next = self
            .pty
            .as_ref()
            .map(|p| p.revision())
            .unwrap_or_else(|| self.revision.get().wrapping_add(1));
        self.last_polled_rev.set(next);
        self.revision.set(next.wrapping_add(1));
        self.revision.set(next);
    }

    /// Reads the current revision signal (subscribing the calling component to updates).
    pub fn revision(&self) -> u64 {
        self.revision.get()
    }

    pub fn is_focused(&self) -> bool {
        self.focused.get()
    }

    pub fn set_focused(&self, focused: bool) {
        if self.focused.get() != focused {
            self.focused.set(focused);
        }
    }

    pub fn is_alive(&self) -> bool {
        self.pty.as_ref().is_some_and(|p| p.is_alive())
    }

    pub fn is_read_only(&self) -> bool {
        let sig = self.read_only_sig.get();
        sig || self.pty.as_ref().is_some_and(|p| p.is_read_only())
    }

    pub fn set_read_only(&self, read_only: bool) {
        if let Some(ref pty) = self.pty {
            pty.set_read_only(read_only);
        }
        if self.read_only_sig.get() != read_only {
            self.read_only_sig.set(read_only);
        }
    }

    pub fn set_scroll_on_keystroke(&self, enabled: bool) {
        if let Some(ref pty) = self.pty {
            pty.set_scroll_on_keystroke(enabled);
        }
    }

    pub fn set_scroll_on_output(&self, enabled: bool) {
        if let Some(ref pty) = self.pty {
            pty.set_scroll_on_output(enabled);
        }
    }

    pub fn dynamic_title(&self) -> Option<String> {
        self.pty.as_ref().and_then(|p| p.dynamic_title())
    }

    pub fn icon_name(&self) -> Option<String> {
        self.pty.as_ref().and_then(|p| p.icon_name())
    }

    pub fn cwd(&self) -> Option<String> {
        self.pty.as_ref().and_then(|p| p.cwd())
    }

    pub fn bell_count(&self) -> u64 {
        self.pty.as_ref().map(|p| p.bell_count()).unwrap_or(0)
    }

    pub fn write_bytes(&self, data: &[u8]) {
        if let Some(ref pty) = self.pty {
            pty.write_bytes(data);
            self.poll();
        }
    }

    pub fn feed_output(&self, data: &[u8]) -> Vec<u8> {
        if let Some(ref pty) = self.pty {
            let replies = pty.feed_output(data);
            self.poll();
            replies
        } else {
            Vec::new()
        }
    }

    pub fn paste_text(&self, text: &str) {
        if let Some(ref pty) = self.pty {
            pty.paste_text(text);
            self.poll();
        }
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Some(ref pty) = self.pty {
            pty.resize(cols, rows);
            self.poll();
        }
    }

    pub fn clear(&self) {
        if let Some(ref pty) = self.pty {
            pty.clear();
            self.clear_selection();
            self.poll();
        }
    }

    pub fn soft_reset(&self) {
        if let Some(ref pty) = self.pty {
            pty.soft_reset();
            self.poll();
        }
    }

    pub fn hard_reset(&self) {
        if let Some(ref pty) = self.pty {
            pty.hard_reset();
            self.clear_selection();
            self.clear_search_results();
            self.poll();
        }
    }

    pub fn set_max_scrollback(&self, max_lines: usize) {
        if let Some(ref pty) = self.pty {
            pty.set_max_scrollback(max_lines);
            self.poll();
        }
    }

    pub fn set_osc_colors(&self, fg_rgb: (u8, u8, u8), bg_rgb: (u8, u8, u8)) {
        if let Some(ref pty) = self.pty {
            pty.set_osc_colors(fg_rgb, bg_rgb);
        }
    }

    pub fn scroll_lines(&self, delta: isize) {
        if let Some(ref pty) = self.pty {
            pty.scroll_lines(delta);
            self.poll();
        }
    }

    pub fn set_scroll_offset(&self, offset: usize) {
        if let Some(ref pty) = self.pty {
            pty.set_scroll_offset(offset);
            self.poll();
        }
    }

    pub fn scroll_to_abs_row(&self, abs_row: usize) {
        if let Some(ref pty) = self.pty {
            pty.scroll_to_abs_row(abs_row);
            self.poll();
        }
    }

    pub fn scroll_to_bottom(&self) {
        if let Some(ref pty) = self.pty {
            pty.scroll_to_bottom();
            self.poll();
        }
    }

    pub fn search_text(
        &self,
        query: &str,
        options: TerminalSearchOptions,
    ) -> Vec<TerminalSearchMatch> {
        self.pty
            .as_ref()
            .map(|p| p.search_text(query, options))
            .unwrap_or_default()
    }

    pub fn word_bounds_at(&self, abs_row: usize, col: usize) -> (usize, usize) {
        self.pty
            .as_ref()
            .map(|p| p.word_bounds_at(abs_row, col))
            .unwrap_or((0, 0))
    }

    pub fn extract_selection_text(&self, sel: TerminalSelection) -> String {
        self.pty
            .as_ref()
            .map(|p| p.extract_selection_text(sel))
            .unwrap_or_default()
    }

    pub fn selection(&self) -> Option<TerminalSelection> {
        self.selection.get()
    }

    pub fn set_selection(&self, sel: Option<TerminalSelection>) {
        if self.selection.get() != sel {
            self.selection.set(sel);
        }
    }

    pub fn clear_selection(&self) {
        self.dragging_anchor.set(None);
        if self.selection.get().is_some() {
            self.selection.set(None);
        }
    }

    pub fn select_all(&self) {
        if let Some(snap) = self.snapshot() {
            if snap.total_lines > 0 && snap.cols > 0 {
                self.set_selection(Some(TerminalSelection::new(
                    TerminalGridPos::new(0, 0),
                    TerminalGridPos::new(snap.total_lines - 1, snap.cols - 1),
                )));
            }
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection.get()?;
        let txt = self.extract_selection_text(sel);
        if txt.is_empty() {
            None
        } else {
            Some(txt)
        }
    }

    pub fn set_search_results(&self, matches: Vec<TerminalSearchMatch>, active: Option<usize>) {
        self.search_matches.set(matches);
        self.active_search_match.set(active);
    }

    pub fn clear_search_results(&self) {
        if !self.search_matches.get().is_empty() {
            self.search_matches.set(Vec::new());
        }
        if self.active_search_match.get().is_some() {
            self.active_search_match.set(None);
        }
    }

    pub fn search_matches(&self) -> Vec<TerminalSearchMatch> {
        self.search_matches.get()
    }

    pub fn active_search_match(&self) -> Option<usize> {
        self.active_search_match.get()
    }

    pub fn snapshot(&self) -> Option<TerminalSnapshot> {
        self.pty.as_ref().map(|p| p.snapshot())
    }

    pub fn visible_plain_text(&self) -> String {
        self.pty
            .as_ref()
            .map(|p| p.visible_plain_text())
            .unwrap_or_default()
    }

    pub fn full_scrollback_plain_text(&self) -> String {
        self.pty
            .as_ref()
            .map(|p| p.full_scrollback_plain_text())
            .unwrap_or_default()
    }
}

/// Hook that spawns and persists a live [`TerminalHandle`] across component re-renders.
pub fn use_terminal(profile: TerminalProfile, cwd: impl Into<String>) -> TerminalHandle {
    let cwd_owned = cwd.into();
    let cell = use_ref(None::<TerminalHandle>);
    let mut slot = cell.borrow_mut();
    slot.get_or_insert_with(|| {
        TerminalHandle::spawn(&profile, &cwd_owned, 80, 24)
            .unwrap_or_else(|_| TerminalHandle::unavailable())
    })
    .clone()
}

/// Computes terminal character `(cols, rows)` from laid-out pane pixel dimensions.
pub fn compute_terminal_grid_size(
    pixel_width: f32,
    pixel_height: f32,
    options: &TerminalOptions,
) -> (u16, u16) {
    let header_h = if options.show_header {
        HEADER_BAR_HEIGHT_PX
    } else {
        0.0
    };
    let scrollbar_w = if options.show_scrollbar { 10.0 } else { 0.0 };
    let usable_w = (pixel_width - options.horizontal_padding - scrollbar_w).max(0.0);
    let usable_h = (pixel_height - options.vertical_padding - header_h).max(0.0);
    let char_w = (options.font_size * options.char_width_ratio).max(4.0);
    let line_h = options.line_height.max(8.0);
    let cols = ((usable_w / char_w).floor() as i32).clamp(20, 400) as u16;
    let rows = ((usable_h / line_h).floor() as i32).clamp(4, 200) as u16;
    (cols, rows)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CellHighlight {
    None,
    Selected,
    SearchMatch,
    ActiveSearchMatch,
}

fn map_offset_to_grid(
    offset_x: f64,
    offset_y: f64,
    options: &TerminalOptions,
    snap: &TerminalSnapshot,
) -> TerminalGridPos {
    let left_pad = options.horizontal_padding * 0.5;
    let top_pad = options.vertical_padding * 0.5
        + if options.show_header {
            HEADER_BAR_HEIGHT_PX
        } else {
            0.0
        };
    let char_w = (options.font_size * options.char_width_ratio).max(4.0) as f64;
    let line_h = options.line_height.max(8.0) as f64;
    let rel_x = (offset_x - left_pad as f64).max(0.0);
    let rel_y = (offset_y - top_pad as f64).max(0.0);
    let col = ((rel_x / char_w).floor() as usize).min(snap.cols.saturating_sub(1));
    let vis_row = ((rel_y / line_h).floor() as usize).min(snap.rows.saturating_sub(1));
    let abs_row = (snap.view_start_abs_row + vis_row).min(snap.total_lines.saturating_sub(1));
    TerminalGridPos::new(abs_row, col)
}

#[allow(clippy::too_many_arguments)]
fn build_span_node(
    text: String,
    run: &TerminalSpanRun,
    highlight: CellHighlight,
    theme: &TerminalTheme,
    is_focused: bool,
    options: &TerminalOptions,
) -> NodeBlueprint {
    let mut fg_css = if run.style.inverse {
        run.style
            .bg
            .to_bg_css_with_theme(theme)
            .unwrap_or_else(|| theme.background.clone())
    } else {
        run.style
            .fg
            .to_css_with_theme(theme, run.style.bold)
            .unwrap_or_else(|| theme.foreground.clone())
    };
    let mut bg_css = if run.style.inverse {
        run.style
            .fg
            .to_css_with_theme(theme, run.style.bold)
            .or_else(|| Some(theme.foreground.clone()))
    } else {
        run.style.bg.to_bg_css_with_theme(theme)
    };

    match highlight {
        CellHighlight::None => {}
        CellHighlight::Selected => {
            bg_css = Some(theme.selection_background.clone());
        }
        CellHighlight::SearchMatch => {
            bg_css = Some("rgba(250, 204, 21, 0.30)".to_string());
        }
        CellHighlight::ActiveSearchMatch => {
            bg_css = Some("rgba(245, 158, 11, 0.82)".to_string());
            fg_css = "#0b0e14".to_string();
        }
    }

    let mut extra_style = String::new();
    if run.is_cursor {
        let show_solid = is_focused && options.caret_visible;
        if is_focused {
            match options.cursor_style {
                TerminalCursorStyle::Line => {
                    if show_solid {
                        extra_style.push_str(&format!(
                            " border-left: 2px solid {}; margin-left: -2px;",
                            theme.cursor
                        ));
                    }
                }
                TerminalCursorStyle::Underline => {
                    if show_solid {
                        extra_style
                            .push_str(&format!(" border-bottom: 2px solid {};", theme.cursor));
                    }
                }
                TerminalCursorStyle::Block => {
                    if show_solid {
                        bg_css = Some(theme.cursor.clone());
                        fg_css = theme.background.clone();
                    }
                }
            }
        } else {
            extra_style.push_str(&format!(" border: 1px solid {};", theme.cursor));
        }
    }

    let mut st = format!("color: {fg_css};");
    if let Some(bg_c) = bg_css {
        st.push_str(&format!(" background-color: {bg_c};"));
    }
    if run.style.bold {
        st.push_str(" font-weight: 700;");
    }
    if run.style.dim {
        st.push_str(" opacity: 0.65;");
    }
    if run.style.italic {
        st.push_str(" font-style: italic;");
    }
    if run.style.underline || run.hyperlink.is_some() {
        st.push_str(" text-decoration: underline;");
    }
    st.push_str(&extra_style);

    let mut attrs = vec![Attribute::property("style", st)];
    if run.is_cursor {
        attrs.push(Attribute::property(
            "data-terminal-cursor",
            if is_focused && options.caret_visible {
                "visible"
            } else if is_focused {
                "blink-off"
            } else {
                "unfocused"
            },
        ));
    }
    if let Some(ref href) = run.hyperlink {
        attrs.push(Attribute::property("data-terminal-hyperlink", href.clone()));
    }
    NodeBlueprint::element(
        Tag::Span,
        vec!["whitespace-pre shrink-0 pointer-events-none".to_string()],
        attrs,
        vec![NodeBlueprint::text(text)],
    )
}

/// Renders an interactive VT100 terminal pane [`NodeBlueprint`] wired to `handle`.
pub fn render_terminal_widget(handle: &TerminalHandle, options: &TerminalOptions) -> NodeBlueprint {
    // Subscribe to reactive output/scroll/resize/selection/search updates.
    let _rev = handle.revision();
    let is_focused = options.focused && handle.is_focused();
    let is_read_only = options.read_only || handle.is_read_only();
    let active_sel = handle.selection();
    let search_matches = handle.search_matches();
    let active_search_idx = handle.active_search_match();
    let theme = options.theme.clone().unwrap_or_default();

    // Sync runtime PTY behavior flags and OSC 10/11 color replies cleanly.
    handle.set_scroll_on_keystroke(options.scroll_on_keystroke);
    handle.set_scroll_on_output(options.scroll_on_output);
    if let (Some(fg_rgb), Some(bg_rgb)) = (
        TerminalTheme::parse_css_hex_rgb(&theme.foreground),
        TerminalTheme::parse_css_hex_rgb(&theme.background),
    ) {
        handle.set_osc_colors(fg_rgb, bg_rgb);
    }

    let mut row_nodes = Vec::new();
    let mut scroll_badge: Option<NodeBlueprint> = None;
    let mut scrollbar_node: Option<NodeBlueprint> = None;
    let mut cols_attr = 80usize;
    let mut rows_attr = 24usize;
    let mut alive_attr = false;
    let mut header_title = options.pane_id.clone();
    let mut visual_bell_active = false;

    if let Some(snap) = handle.snapshot() {
        cols_attr = snap.cols;
        rows_attr = snap.rows;
        alive_attr = snap.alive;

        if let Some(ref t) = snap.title {
            header_title = t.clone();
        }

        // Notify live OSC title callback whenever title updates.
        if let Some(ref cb) = options.on_title_change {
            let mut prev = handle.last_reported_title.borrow_mut();
            if *prev != snap.title {
                *prev = snap.title.clone();
                if let Some(ref next_title) = snap.title {
                    cb(next_title.clone());
                }
            }
        }

        // Visual bell edge detection.
        if snap.bell_count > handle.last_bell_seen.get() {
            handle.last_bell_seen.set(snap.bell_count);
            if options.visual_bell {
                handle
                    .bell_flash_until
                    .set(Some(Instant::now() + Duration::from_millis(150)));
            }
        }
        if let Some(until) = handle.bell_flash_until.get() {
            if Instant::now() < until {
                visual_bell_active = true;
            } else {
                handle.bell_flash_until.set(None);
            }
        }

        let font_family_css = options
            .font_family
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|ff| format!(" font-family: {ff};"))
            .unwrap_or_default();

        let sel_row_range = active_sel.map(|s| {
            let (a, b) = s.normalized();
            (a.abs_row, b.abs_row)
        });

        for (r_idx, runs) in snap.lines.iter().enumerate() {
            let abs_row = snap.view_start_abs_row + r_idx;
            let row_has_sel = sel_row_range
                .is_some_and(|(lo, hi)| abs_row >= lo && abs_row <= hi);
            let row_matches: Vec<(usize, TerminalSearchMatch)> = if search_matches.is_empty() {
                Vec::new()
            } else {
                search_matches
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.abs_row == abs_row)
                    .map(|(i, &m)| (i, m))
                    .collect()
            };
            let needs_overlay = row_has_sel || !row_matches.is_empty();

            let mut spans = Vec::with_capacity(runs.len().max(1));
            if runs.is_empty() {
                spans.push(NodeBlueprint::text(" "));
            } else {
                for run in runs {
                    if !needs_overlay {
                        spans.push(build_span_node(
                            run.text.clone(),
                            run,
                            CellHighlight::None,
                            &theme,
                            is_focused,
                            options,
                        ));
                    } else {
                        let mut cur_kind = CellHighlight::None;
                        let mut cur_text = String::new();
                        for (offset, ch) in run.text.chars().enumerate() {
                            let col = run.start_col + offset;
                            let mut kind = CellHighlight::None;
                            if active_sel.is_some_and(|s| s.contains_cell(abs_row, col)) {
                                kind = CellHighlight::Selected;
                            }
                            for &(m_idx, m) in &row_matches {
                                if col >= m.start_col && col < m.end_col {
                                    if active_search_idx == Some(m_idx) {
                                        kind = CellHighlight::ActiveSearchMatch;
                                        break;
                                    } else if kind == CellHighlight::None {
                                        kind = CellHighlight::SearchMatch;
                                    }
                                }
                            }
                            if !cur_text.is_empty() && kind != cur_kind {
                                spans.push(build_span_node(
                                    std::mem::take(&mut cur_text),
                                    run,
                                    cur_kind,
                                    &theme,
                                    is_focused,
                                    options,
                                ));
                            }
                            cur_kind = kind;
                            cur_text.push(ch);
                        }
                        if !cur_text.is_empty() {
                            spans.push(build_span_node(
                                cur_text, run, cur_kind, &theme, is_focused, options,
                            ));
                        }
                    }
                }
            }

            row_nodes.push(NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center font-mono whitespace-pre shrink-0 overflow-hidden pointer-events-none".to_string()],
                vec![
                    Attribute::property("data-term-row", r_idx.to_string()),
                    Attribute::property(
                        "style",
                        format!(
                            "height: {:.1}px; line-height: {:.1}px; font-size: {:.1}px;{font_family_css}",
                            options.line_height, options.line_height, options.font_size
                        ),
                    ),
                ],
                spans,
            ));
        }

        if snap.scroll_offset > 0 {
            let h_bot = handle.clone();
            let offset = snap.scroll_offset;
            scroll_badge = Some(NodeBlueprint::element(
                Tag::Button,
                vec!["absolute right-4 bottom-2 px-2 py-0.5 rounded border text-[11px] cursor-pointer whitespace-nowrap".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; border-color: {}; color: {};",
                            theme.badge_background, theme.border, theme.foreground
                        ),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        h_bot.scroll_to_bottom();
                    }),
                ],
                vec![NodeBlueprint::text(format!(
                    "↑ {} lines (click to jump to bottom)",
                    offset
                ))],
            ));
        }

        if options.show_scrollbar && snap.max_scroll > 0 {
            let header_h = if options.show_header {
                HEADER_BAR_HEIGHT_PX
            } else {
                0.0
            };
            let (_, pane_h) = handle.viewport_px.get();
            let track_h = (pane_h - header_h - 8.0).max(48.0);
            let total_f = snap.total_lines.max(1) as f32;
            let visible_frac = (snap.rows as f32 / total_f).clamp(0.08, 1.0);
            let thumb_h = (track_h * visible_frac).clamp(22.0, track_h);
            let progress_from_top = 1.0 - (snap.scroll_offset as f32 / snap.max_scroll as f32);
            let thumb_top = (track_h - thumb_h) * progress_from_top.clamp(0.0, 1.0);
            let max_s = snap.max_scroll;
            let h_sb = handle.clone();

            scrollbar_node = Some(NodeBlueprint::element(
                Tag::Div,
                vec!["absolute right-0.5 w-[7px] rounded-full cursor-pointer".to_string()],
                vec![
                    Attribute::property("data-terminal-scrollbar", "true"),
                    Attribute::property(
                        "style",
                        format!(
                            "top: {:.1}px; bottom: 4px; background-color: rgba(148, 163, 184, 0.12);",
                            header_h + 4.0
                        ),
                    ),
                    Attribute::event_listener(EventType::MouseDown, move |e: Event| {
                        e.stop_propagation();
                        let frac = ((e.offset_y as f32) / track_h).clamp(0.0, 1.0);
                        let target_offset = ((1.0 - frac) * max_s as f32).round() as usize;
                        h_sb.set_scroll_offset(target_offset);
                    }),
                ],
                vec![NodeBlueprint::element(
                    Tag::Div,
                    vec!["w-full rounded-full pointer-events-none".to_string()],
                    vec![Attribute::property(
                        "style",
                        format!(
                            "margin-top: {:.1}px; height: {:.1}px; background-color: rgba(148, 163, 184, 0.48);",
                            thumb_top, thumb_h
                        ),
                    )],
                    vec![],
                )],
            ));
        }
    } else {
        row_nodes.push(NodeBlueprint::element(
            Tag::Div,
            vec!["font-mono text-[12px]".to_string()],
            vec![Attribute::property("style", format!("color: {};", theme.muted))],
            vec![NodeBlueprint::text(
                "Terminal shell process unavailable on this platform.",
            )],
        ));
    }

    let mut pane_children = Vec::with_capacity(row_nodes.len() + 3);
    if options.show_header {
        let dot_color = if alive_attr { "#22c55e" } else { "#64748b" };
        let mut header_right = Vec::new();
        if is_read_only {
            header_right.push(NodeBlueprint::element(
                Tag::Span,
                vec!["px-1.5 py-0.5 rounded text-[10px] font-semibold".to_string()],
                vec![Attribute::property(
                    "style",
                    "background-color: rgba(245, 158, 11, 0.16); color: #fbbf24;",
                )],
                vec![NodeBlueprint::text("RO")],
            ));
        }
        header_right.push(NodeBlueprint::element(
            Tag::Span,
            vec!["text-[10px] font-mono".to_string()],
            vec![Attribute::property("style", format!("color: {};", theme.muted))],
            vec![NodeBlueprint::text(format!("{cols_attr}×{rows_attr}"))],
        ));
        pane_children.push(NodeBlueprint::element(
            Tag::Div,
            vec!["w-full shrink-0 flex items-center justify-between px-3 border-b select-none".to_string()],
            vec![
                Attribute::property("data-terminal-header", "true"),
                Attribute::property(
                    "style",
                    format!(
                        "height: {:.1}px; background-color: {}; border-color: {}; color: {};",
                        HEADER_BAR_HEIGHT_PX, theme.badge_background, theme.border, theme.foreground
                    ),
                ),
            ],
            vec![
                NodeBlueprint::element(
                    Tag::Div,
                    vec!["flex items-center gap-2 min-w-0".to_string()],
                    vec![],
                    vec![
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["w-2 h-2 rounded-full shrink-0".to_string()],
                            vec![Attribute::property(
                                "style",
                                format!("background-color: {dot_color};"),
                            )],
                            vec![],
                        ),
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["text-[11px] font-medium truncate".to_string()],
                            vec![Attribute::property("data-terminal-title", header_title.clone())],
                            vec![NodeBlueprint::text(header_title)],
                        ),
                    ],
                ),
                NodeBlueprint::element(
                    Tag::Div,
                    vec!["flex items-center gap-2 shrink-0".to_string()],
                    vec![],
                    header_right,
                ),
            ],
        ));
    }

    let body_padding_class = if options.show_header {
        "flex-1 w-full min-h-0 flex flex-col px-3 py-1.5 overflow-hidden pointer-events-none"
    } else {
        "flex-1 w-full min-h-0 flex flex-col overflow-hidden pointer-events-none"
    };
    pane_children.push(NodeBlueprint::element(
        Tag::Div,
        vec![body_padding_class.to_string()],
        vec![],
        row_nodes,
    ));

    if let Some(sb) = scroll_badge {
        pane_children.push(sb);
    }
    if let Some(bar) = scrollbar_node {
        pane_children.push(bar);
    }

    let h_down = handle.clone();
    let h_move = handle.clone();
    let h_up = handle.clone();
    let h_wheel = handle.clone();
    let h_key = handle.clone();
    let h_inp = handle.clone();
    let h_resize = handle.clone();
    let on_focus = options.on_focus.clone();
    let on_copy = options.on_copy.clone();
    let on_paste_down = options.on_paste_request.clone();
    let on_paste_key = options.on_paste_request.clone();
    let on_context_menu = options.on_context_menu.clone();
    let down_opts = options.clone();
    let move_opts = options.clone();
    let resize_opts = options.clone();
    let ro_flag = is_read_only;

    let base_pad_cls = if options.show_header {
        "flex-1 w-full h-full min-w-0 min-h-0 flex flex-col relative overflow-hidden cursor-text outline-none"
    } else {
        "flex-1 w-full h-full min-w-0 min-h-0 flex flex-col relative overflow-hidden px-3 py-1.5 cursor-text outline-none"
    };
    let pane_classes = if options.class.is_empty() {
        base_pad_cls.to_string()
    } else {
        format!("{base_pad_cls} {}", options.class)
    };

    let mut root_style = format!(
        "background-color: {}; border-color: {}; color: {};",
        theme.background, theme.border, theme.foreground
    );
    if visual_bell_active {
        root_style.push_str(&format!(
            " box-shadow: inset 0 0 0 2px {};",
            theme.cursor
        ));
    }

    let mut attrs = vec![
        Attribute::property("tabindex", "0"),
        Attribute::property("role", "textbox"),
        Attribute::property("aria-label", "Interactive Terminal"),
        Attribute::property("data-terminal-pane", options.pane_id.clone()),
        Attribute::property(
            "data-terminal-focused",
            if is_focused { "true" } else { "false" },
        ),
        Attribute::property(
            "data-terminal-alive",
            if alive_attr { "true" } else { "false" },
        ),
        Attribute::property(
            "data-terminal-readonly",
            if is_read_only { "true" } else { "false" },
        ),
        Attribute::property("data-terminal-cols", cols_attr.to_string()),
        Attribute::property("data-terminal-rows", rows_attr.to_string()),
        Attribute::property("style", root_style),
        Attribute::event_listener(EventType::MouseDown, move |e: Event| {
            e.stop_propagation();
            h_down.set_focused(true);
            if let Some(ref cb) = on_focus {
                cb();
            }
            if e.button == 2 {
                if let Some(ref ctx_cb) = on_context_menu {
                    ctx_cb(e.client_x, e.client_y);
                } else if !ro_flag {
                    if let Some(ref paste_cb) = on_paste_down {
                        if let Some(clip) = paste_cb() {
                            h_down.paste_text(&clip);
                        }
                    }
                }
                return;
            }
            if e.button == 0 {
                if let Some(snap) = h_down.snapshot() {
                    let pos = map_offset_to_grid(e.offset_x, e.offset_y, &down_opts, &snap);
                    let now = Instant::now();
                    let prev = h_down.click_tracker.get();
                    let rapid = prev
                        .at
                        .is_some_and(|t| now.duration_since(t) <= Duration::from_millis(380))
                        && prev.abs_row == pos.abs_row
                        && prev.col.abs_diff(pos.col) <= 1;
                    let next_count = if rapid { (prev.count % 3) + 1 } else { 1 };
                    h_down.click_tracker.set(ClickTracker {
                        at: Some(now),
                        abs_row: pos.abs_row,
                        col: pos.col,
                        count: next_count,
                    });
                    match next_count {
                        2 => {
                            let (c0, c1) = h_down.word_bounds_at(pos.abs_row, pos.col);
                            h_down.dragging_anchor.set(None);
                            h_down.set_selection(Some(TerminalSelection::new(
                                TerminalGridPos::new(pos.abs_row, c0),
                                TerminalGridPos::new(pos.abs_row, c1),
                            )));
                        }
                        3 => {
                            h_down.dragging_anchor.set(None);
                            h_down.set_selection(Some(TerminalSelection::new(
                                TerminalGridPos::new(pos.abs_row, 0),
                                TerminalGridPos::new(pos.abs_row, snap.cols.saturating_sub(1)),
                            )));
                        }
                        _ => {
                            h_down.dragging_anchor.set(Some(pos));
                            h_down.set_selection(None);
                        }
                    }
                }
            }
        }),
        Attribute::event_listener(EventType::MouseMove, move |e: Event| {
            let Some(anchor) = h_move.dragging_anchor.get() else {
                return;
            };
            if e.buttons != 0 && (e.buttons & 1) == 0 {
                h_move.dragging_anchor.set(None);
                return;
            }
            if let Some(snap) = h_move.snapshot() {
                let pos = map_offset_to_grid(e.offset_x, e.offset_y, &move_opts, &snap);
                if pos != anchor || h_move.selection().is_some() {
                    h_move.set_selection(Some(TerminalSelection::new(anchor, pos)));
                }
            }
        }),
        Attribute::event_listener(EventType::MouseUp, move |_e: Event| {
            h_up.dragging_anchor.set(None);
        }),
        Attribute::event_listener(EventType::Wheel, move |e: Event| {
            e.prevent_default();
            e.stop_propagation();
            let lines_delta = if e.delta_y < 0.0 { 3 } else { -3 };
            h_wheel.scroll_lines(lines_delta);
        }),
        Attribute::event_listener(EventType::KeyDown, move |e: Event| {
            let Some(pty) = h_key.pty() else {
                return;
            };
            if e.meta_key {
                return;
            }
            if e.shift_key && !e.ctrl_key && !e.alt_key {
                if e.key == "PageUp" {
                    e.prevent_default();
                    e.stop_propagation();
                    h_key.scroll_lines(10);
                    return;
                }
                if e.key == "PageDown" {
                    e.prevent_default();
                    e.stop_propagation();
                    h_key.scroll_lines(-10);
                    return;
                }
            }
            if e.ctrl_key && e.shift_key {
                let low = e.key.to_ascii_lowercase();
                if low == "c" {
                    e.prevent_default();
                    e.stop_propagation();
                    if let Some(ref copy_cb) = on_copy {
                        let text = h_key
                            .selected_text()
                            .unwrap_or_else(|| h_key.visible_plain_text());
                        copy_cb(text);
                    }
                    return;
                }
                if low == "v" {
                    e.prevent_default();
                    e.stop_propagation();
                    if !ro_flag && !h_key.is_read_only() {
                        if let Some(ref paste_cb) = on_paste_key {
                            if let Some(clip) = paste_cb() {
                                h_key.paste_text(&clip);
                            }
                        }
                    }
                    return;
                }
                if low == "k" {
                    e.prevent_default();
                    e.stop_propagation();
                    if !ro_flag && !h_key.is_read_only() {
                        h_key.clear();
                    }
                    return;
                }
            }
            if ro_flag || h_key.is_read_only() {
                return;
            }
            if let Some(bytes) = dom_key_to_pty_bytes(
                &e.key,
                e.ctrl_key,
                e.alt_key,
                e.shift_key,
                pty.app_cursor_keys(),
            ) {
                e.prevent_default();
                e.stop_propagation();
                h_key.clear_selection();
                h_key.write_bytes(&bytes);
            }
        }),
        Attribute::event_listener(EventType::Input, move |e: Event| {
            if ro_flag || h_inp.is_read_only() {
                return;
            }
            let text = if !e.value.is_empty() {
                e.value.as_str()
            } else if let Some(ref data) = e.data {
                data.as_str()
            } else {
                ""
            };
            if !text.is_empty() && text.chars().all(|c| !c.is_control() && c != '\x7f') {
                e.prevent_default();
                e.stop_propagation();
                h_inp.clear_selection();
                h_inp.write_bytes(text.as_bytes());
            }
        }),
    ];

    if options.auto_resize {
        attrs.push(Attribute::event_listener(EventType::Resize, move |e: Event| {
            if e.width > 0.0 && e.height > 0.0 {
                h_resize.viewport_px.set((e.width as f32, e.height as f32));
                let (cols, rows) =
                    compute_terminal_grid_size(e.width as f32, e.height as f32, &resize_opts);
                h_resize.resize(cols, rows);
            }
        }));
    }

    NodeBlueprint::element(Tag::Div, vec![pane_classes], attrs, pane_children)
}

/// Drop-in RSX `<TerminalWidget handle={...} options={...} />` component.
#[component]
pub fn TerminalWidget(handle: TerminalHandle, options: Option<TerminalOptions>) -> View {
    let opts = options.unwrap_or_default();
    View {
        root: render_terminal_widget(&handle, &opts),
    }
}
