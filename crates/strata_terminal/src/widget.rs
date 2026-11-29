//! Drop-in interactive `<TerminalWidget>` Strata UI component, reactive [`TerminalHandle`],
//! and [`use_terminal`] hook.
//!
//! Features:
//! - Semantic `data-terminal-pane` / `data-terminal-focused` / `data-terminal-cursor` attributes
//! - Automatic `ResizeObserver` (`EventType::Resize`) grid sizing (`TIOCSWINSZ`)
//! - Full keyboard, readline meta/ctrl chords, IME commit, scrollback wheel, and clipboard hooks
//! - `--strata-terminal-*` CSS custom property theming with customizable 16-color ANSI palette

#![allow(non_snake_case)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use strata_dom::{use_ref, Attribute, Event, EventType, NodeBlueprint, Signal, Tag, View};
use strata_macro::component;

use crate::emulator::TerminalSnapshot;
use crate::keymap::dom_key_to_pty_bytes;
use crate::profile::TerminalProfile;
use crate::pty::{PtySpawnOptions, PtyTerminal};
use crate::theme::TerminalTheme;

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
    /// Optional explicit theme override; defaults to [`TerminalTheme::dark()`] (`--strata-terminal-*` CSS tokens).
    pub theme: Option<TerminalTheme>,
    /// Extra utility classes appended to the terminal pane root element.
    pub class: String,
    /// Invoked when the user clicks/focuses this terminal pane.
    pub on_focus: Option<Rc<dyn Fn()>>,
    /// Invoked when the user copies visible terminal text (`Ctrl+Shift+C`).
    pub on_copy: Option<Rc<dyn Fn(String)>>,
    /// Invoked on `Ctrl+Shift+V` or right-click to fetch clipboard text to paste into the PTY.
    pub on_paste_request: Option<Rc<dyn Fn() -> Option<String>>>,
}

impl std::fmt::Debug for TerminalOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalOptions")
            .field("pane_id", &self.pane_id)
            .field("font_size", &self.font_size)
            .field("line_height", &self.line_height)
            .field("char_width_ratio", &self.char_width_ratio)
            .field("cursor_style", &self.cursor_style)
            .field("caret_visible", &self.caret_visible)
            .field("focused", &self.focused)
            .field("auto_resize", &self.auto_resize)
            .field("theme", &self.theme)
            .field("class", &self.class)
            .field("on_focus", &self.on_focus.as_ref().map(|_| "<callback>"))
            .field("on_copy", &self.on_copy.as_ref().map(|_| "<callback>"))
            .field(
                "on_paste_request",
                &self.on_paste_request.as_ref().map(|_| "<callback>"),
            )
            .finish()
    }
}

impl Default for TerminalOptions {
    fn default() -> Self {
        Self {
            pane_id: "terminal-0".to_string(),
            font_size: 13.0,
            line_height: 18.0,
            char_width_ratio: 0.60,
            cursor_style: TerminalCursorStyle::Block,
            caret_visible: true,
            focused: true,
            auto_resize: true,
            horizontal_padding: 24.0,
            vertical_padding: 12.0,
            theme: None,
            class: String::new(),
            on_focus: None,
            on_copy: None,
            on_paste_request: None,
        }
    }
}

/// Reactive UI handle wrapping a live [`PtyTerminal`] alongside a fine-grained [`Signal<u64>`].
///
/// Call [`TerminalHandle::poll`] from your application's `on_frame` hook (or periodic timer)
/// to detect asynchronous PTY output from the background reader thread and notify Strata UI.
#[derive(Clone)]
pub struct TerminalHandle {
    pty: Option<Arc<PtyTerminal>>,
    revision: Signal<u64>,
    last_polled_rev: Rc<Cell<u64>>,
    focused: Signal<bool>,
}

impl std::fmt::Debug for TerminalHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TerminalHandle")
            .field("has_pty", &self.pty.is_some())
            .field("alive", &self.is_alive())
            .field("revision", &self.revision.get())
            .field("focused", &self.focused.get())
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
        Self {
            pty: Some(pty),
            revision: Signal::new(rev),
            last_polled_rev: Rc::new(Cell::new(rev)),
            focused: Signal::new(true),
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
        }
    }

    /// Returns a reference to the underlying [`PtyTerminal`], if available.
    pub fn pty(&self) -> Option<&Arc<PtyTerminal>> {
        self.pty.as_ref()
    }

    /// Checks whether the background PTY reader thread produced new output since the last poll.
    ///
    /// Returns `true` and bumps the internal reactive signal when output changed.
    pub fn poll(&self) -> bool {
        let Some(ref pty) = self.pty else {
            return false;
        };
        let rev = pty.revision();
        if rev != self.last_polled_rev.get() {
            self.last_polled_rev.set(rev);
            self.revision.set(rev);
            true
        } else {
            false
        }
    }

    /// Forces a reactive UI re-render of this terminal widget.
    pub fn notify(&self) {
        let next = self
            .pty
            .as_ref()
            .map(|p| p.revision())
            .unwrap_or_else(|| self.revision.get().wrapping_add(1));
        self.last_polled_rev.set(next);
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

    pub fn dynamic_title(&self) -> Option<String> {
        self.pty.as_ref().and_then(|p| p.dynamic_title())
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
            self.poll();
        }
    }

    pub fn scroll_lines(&self, delta: isize) {
        if let Some(ref pty) = self.pty {
            pty.scroll_lines(delta);
            self.poll();
        }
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
    let usable_w = (pixel_width - options.horizontal_padding).max(0.0);
    let usable_h = (pixel_height - options.vertical_padding).max(0.0);
    let char_w = (options.font_size * options.char_width_ratio).max(4.0);
    let line_h = options.line_height.max(8.0);
    let cols = ((usable_w / char_w).floor() as i32).clamp(20, 400) as u16;
    let rows = ((usable_h / line_h).floor() as i32).clamp(4, 200) as u16;
    (cols, rows)
}

/// Renders an interactive VT100 terminal pane [`NodeBlueprint`] wired to `handle`.
pub fn render_terminal_widget(handle: &TerminalHandle, options: &TerminalOptions) -> NodeBlueprint {
    // Subscribe to reactive output/scroll/resize updates.
    let _rev = handle.revision();
    let is_focused = options.focused && handle.is_focused();
    let theme = options.theme.clone().unwrap_or_default();

    let mut row_nodes = Vec::new();
    let mut scroll_badge: Option<NodeBlueprint> = None;
    let mut cols_attr = 80usize;
    let mut rows_attr = 24usize;
    let mut alive_attr = false;

    if let Some(snap) = handle.snapshot() {
        cols_attr = snap.cols;
        rows_attr = snap.rows;
        alive_attr = snap.alive;

        for (r_idx, runs) in snap.lines.iter().enumerate() {
            let mut spans = Vec::with_capacity(runs.len().max(1));
            if runs.is_empty() {
                spans.push(NodeBlueprint::text(" "));
            } else {
                for run in runs {
                    let mut fg_css = if run.style.inverse {
                        run.style
                            .bg
                            .to_bg_css_with_theme(&theme)
                            .unwrap_or_else(|| theme.background.clone())
                    } else {
                        run.style
                            .fg
                            .to_css_with_theme(&theme, run.style.bold)
                            .unwrap_or_else(|| theme.foreground.clone())
                    };
                    let mut bg_css = if run.style.inverse {
                        run.style
                            .fg
                            .to_css_with_theme(&theme, run.style.bold)
                            .or_else(|| Some(theme.foreground.clone()))
                    } else {
                        run.style.bg.to_bg_css_with_theme(&theme)
                    };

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
                                        extra_style.push_str(&format!(
                                            " border-bottom: 2px solid {};",
                                            theme.cursor
                                        ));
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
                            extra_style
                                .push_str(&format!(" border: 1px solid {};", theme.cursor));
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
                    if run.style.underline {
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
                    spans.push(NodeBlueprint::element(
                        Tag::Span,
                        vec!["whitespace-pre shrink-0 pointer-events-none".to_string()],
                        attrs,
                        vec![NodeBlueprint::text(run.text.clone())],
                    ));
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
                            "height: {:.1}px; line-height: {:.1}px; font-size: {:.1}px;",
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
                vec!["absolute right-2 bottom-2 px-2 py-0.5 rounded border text-[11px] cursor-pointer whitespace-nowrap".to_string()],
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
                        h_bot.scroll_lines(-(offset as isize));
                    }),
                ],
                vec![NodeBlueprint::text(format!(
                    "↑ {} lines (click to jump to bottom)",
                    offset
                ))],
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

    let mut pane_children = row_nodes;
    if let Some(sb) = scroll_badge {
        pane_children.push(sb);
    }

    let h_down = handle.clone();
    let h_wheel = handle.clone();
    let h_key = handle.clone();
    let h_inp = handle.clone();
    let h_resize = handle.clone();
    let on_focus = options.on_focus.clone();
    let on_copy = options.on_copy.clone();
    let on_paste_down = options.on_paste_request.clone();
    let on_paste_key = options.on_paste_request.clone();
    let resize_opts = options.clone();

    let pane_classes = if options.class.is_empty() {
        "flex-1 w-full h-full min-w-0 min-h-0 flex flex-col relative overflow-hidden px-3 py-1.5 cursor-text outline-none".to_string()
    } else {
        format!(
            "flex-1 w-full h-full min-w-0 min-h-0 flex flex-col relative overflow-hidden px-3 py-1.5 cursor-text outline-none {}",
            options.class
        )
    };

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
        Attribute::property("data-terminal-cols", cols_attr.to_string()),
        Attribute::property("data-terminal-rows", rows_attr.to_string()),
        Attribute::property(
            "style",
            format!(
                "background-color: {}; border-color: {}; color: {};",
                theme.background, theme.border, theme.foreground
            ),
        ),
        Attribute::event_listener(EventType::MouseDown, move |e: Event| {
            e.stop_propagation();
            h_down.set_focused(true);
            if let Some(ref cb) = on_focus {
                cb();
            }
            if e.button == 2 {
                if let Some(ref paste_cb) = on_paste_down {
                    if let Some(clip) = paste_cb() {
                        h_down.paste_text(&clip);
                    }
                }
            }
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
                        copy_cb(h_key.visible_plain_text());
                    }
                    return;
                }
                if low == "v" {
                    e.prevent_default();
                    e.stop_propagation();
                    if let Some(ref paste_cb) = on_paste_key {
                        if let Some(clip) = paste_cb() {
                            h_key.paste_text(&clip);
                        }
                    }
                    return;
                }
                if low == "k" {
                    e.prevent_default();
                    e.stop_propagation();
                    h_key.clear();
                    return;
                }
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
                h_key.write_bytes(&bytes);
            }
        }),
        Attribute::event_listener(EventType::Input, move |e: Event| {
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
                h_inp.write_bytes(text.as_bytes());
            }
        }),
    ];

    if options.auto_resize {
        attrs.push(Attribute::event_listener(EventType::Resize, move |e: Event| {
            if e.width > 0.0 && e.height > 0.0 {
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
