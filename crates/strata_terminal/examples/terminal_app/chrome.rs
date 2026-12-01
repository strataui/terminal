//! Custom Strata CSD headerbar, auto-hiding tab bar, Find bar, Hamburger popover menu,
//! right-click context menu, and Help / About modals for `terminal_app`.

use std::rc::Rc;

use strata::prelude::*;
use strata_dom::{Attribute, Event, EventType, NodeBlueprint, Tag};
use strata_platform::WindowId;

use crate::config::TerminalAppConfig;

/// Semantic Strata Obsidian / Daylight chrome palette.
#[derive(Clone, Copy)]
pub struct ChromePalette {
    pub window_bg: &'static str,
    pub header_bg: &'static str,
    pub tab_bar_bg: &'static str,
    pub surface: &'static str,
    pub popover_bg: &'static str,
    pub border: &'static str,
    pub border_strong: &'static str,
    pub fg: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
    pub accent_soft: &'static str,
}

impl ChromePalette {
    pub fn from_config(cfg: &TerminalAppConfig) -> Self {
        if cfg.is_light_chrome() {
            Self {
                window_bg: "#f8fafc",
                header_bg: "#edf2f7",
                tab_bar_bg: "#e2e8f0",
                surface: "#ffffff",
                popover_bg: "#ffffff",
                border: "#cbd5e1",
                border_strong: "#94a3b8",
                fg: "#0f172a",
                muted: "#64748b",
                accent: "#0284c7",
                accent_soft: "rgba(2, 132, 199, 0.14)",
            }
        } else {
            Self {
                window_bg: "#0b0e14",
                header_bg: "#101520",
                tab_bar_bg: "#0d111a",
                surface: "#151c2c",
                popover_bg: "#131926",
                border: "#1e293b",
                border_strong: "#2b3952",
                fg: "#e2e8f0",
                muted: "#94a3b8",
                accent: "#38bdf8",
                accent_soft: "rgba(56, 189, 248, 0.16)",
            }
        }
    }
}

/// Read-only display state for a single tab in the tab bar.
#[derive(Clone)]
pub struct TabChipInfo {
    pub id: u64,
    pub title: String,
    pub alive: bool,
    pub active: bool,
}

/// Active overlay/menu flags passed into chrome builders.
#[derive(Clone)]
pub struct ChromeState<'a> {
    pub window_id: WindowId,
    pub config: &'a TerminalAppConfig,
    pub title: String,
    pub dims: String,
    pub tabs: Vec<TabChipInfo>,
    pub zoom_pct: i32,
    pub read_only: bool,
    pub fullscreen: bool,
    pub menu_open: bool,
    pub advanced_open: bool,
    pub profile_picker_open: bool,
    pub find_open: bool,
    pub find_query: String,
    pub find_case_sensitive: bool,
    pub find_whole_word: bool,
    pub find_match_count: usize,
    pub find_active_idx: Option<usize>,
    pub context_menu: Option<(f64, f64)>,
    pub help_open: bool,
    pub about_open: bool,
    pub toast_text: Option<String>,
}

/// Action callbacks wired by `TerminalWindowState` into the chrome UI.
#[derive(Clone)]
pub struct ChromeActions {
    pub on_new_tab_default: Rc<dyn Fn()>,
    pub on_new_tab_profile: Rc<dyn Fn(String)>,
    pub on_select_tab: Rc<dyn Fn(u64)>,
    pub on_close_tab: Rc<dyn Fn(u64)>,
    pub on_toggle_profile_picker: Rc<dyn Fn()>,
    pub on_toggle_find: Rc<dyn Fn()>,
    pub on_close_find: Rc<dyn Fn()>,
    pub on_find_query_change: Rc<dyn Fn(String)>,
    pub on_find_prev: Rc<dyn Fn()>,
    pub on_find_next: Rc<dyn Fn()>,
    pub on_toggle_find_case: Rc<dyn Fn()>,
    pub on_toggle_find_whole_word: Rc<dyn Fn()>,
    pub on_toggle_menu: Rc<dyn Fn()>,
    pub on_toggle_advanced: Rc<dyn Fn()>,
    pub on_dismiss_overlays: Rc<dyn Fn()>,
    pub on_zoom_out: Rc<dyn Fn()>,
    pub on_zoom_reset: Rc<dyn Fn()>,
    pub on_zoom_in: Rc<dyn Fn()>,
    pub on_new_window: Rc<dyn Fn()>,
    pub on_toggle_fullscreen: Rc<dyn Fn()>,
    pub on_toggle_read_only: Rc<dyn Fn()>,
    pub on_soft_reset: Rc<dyn Fn()>,
    pub on_reset_and_clear: Rc<dyn Fn()>,
    pub on_copy_selection_or_visible: Rc<dyn Fn()>,
    pub on_copy_all: Rc<dyn Fn()>,
    pub on_paste: Rc<dyn Fn()>,
    pub on_select_all: Rc<dyn Fn()>,
    pub on_save_contents: Rc<dyn Fn()>,
    pub on_open_preferences: Rc<dyn Fn()>,
    pub on_open_help: Rc<dyn Fn()>,
    pub on_open_about: Rc<dyn Fn()>,
    pub on_close_modals: Rc<dyn Fn()>,
}

fn csd_icon_button(
    pal: ChromePalette,
    label: &str,
    title: &str,
    active: bool,
    on_click: Rc<dyn Fn()>,
) -> NodeBlueprint {
    let bg = if active { pal.accent_soft } else { pal.surface };
    let border = if active { pal.accent } else { pal.border };
    let color = if active { pal.accent } else { pal.fg };
    NodeBlueprint::element(
        Tag::Button,
        vec!["h-[26px] min-w-[28px] px-2 rounded-md border flex items-center justify-center text-[12px] font-medium cursor-pointer select-none shrink-0".to_string()],
        vec![
            Attribute::property("title", title.to_string()),
            Attribute::property(
                "style",
                format!("background-color: {bg}; border-color: {border}; color: {color};"),
            ),
            Attribute::event_listener(EventType::Click, move |e: Event| {
                e.stop_propagation();
                on_click();
            }),
        ],
        vec![NodeBlueprint::text(label.to_string())],
    )
}

fn csd_win_button(
    pal: ChromePalette,
    glyph: &str,
    title: &str,
    is_close: bool,
    on_click: Rc<dyn Fn()>,
) -> NodeBlueprint {
    let bg = if is_close {
        "rgba(239, 68, 68, 0.16)"
    } else {
        pal.surface
    };
    let fg = if is_close { "#f87171" } else { pal.muted };
    let border = if is_close {
        "rgba(239, 68, 68, 0.35)"
    } else {
        pal.border
    };
    NodeBlueprint::element(
        Tag::Button,
        vec!["w-[24px] h-[24px] rounded-full border flex items-center justify-center text-[12px] font-semibold cursor-pointer select-none shrink-0".to_string()],
        vec![
            Attribute::property("title", title.to_string()),
            Attribute::property(
                "style",
                format!("background-color: {bg}; border-color: {border}; color: {fg};"),
            ),
            Attribute::event_listener(EventType::Click, move |e: Event| {
                e.stop_propagation();
                on_click();
            }),
        ],
        vec![NodeBlueprint::text(glyph.to_string())],
    )
}

/// Renders the custom 38px Strata CSD top header bar.
pub fn render_header_bar(state: &ChromeState<'_>, actions: &ChromeActions) -> NodeBlueprint {
    let pal = ChromePalette::from_config(state.config);
    let win_id = state.window_id;
    let multi_profiles = state.config.profiles.len() > 1;

    let mut left_items = vec![csd_icon_button(
        pal,
        "+",
        "New Tab (Ctrl+Shift+T)",
        false,
        Rc::clone(&actions.on_new_tab_default),
    )];
    if multi_profiles {
        left_items.push(csd_icon_button(
            pal,
            "▾",
            "New Tab with Profile",
            state.profile_picker_open,
            Rc::clone(&actions.on_toggle_profile_picker),
        ));
    }

    let mut center_pills = Vec::new();
    if state.read_only {
        center_pills.push(NodeBlueprint::element(
            Tag::Span,
            vec!["px-1.5 py-0.5 rounded text-[10px] font-semibold shrink-0".to_string()],
            vec![Attribute::property(
                "style",
                "background-color: rgba(245, 158, 11, 0.16); color: #fbbf24;",
            )],
            vec![NodeBlueprint::text("READ-ONLY")],
        ));
    }
    if state.zoom_pct != 100 {
        center_pills.push(NodeBlueprint::element(
            Tag::Span,
            vec!["px-1.5 py-0.5 rounded font-mono text-[10px] shrink-0".to_string()],
            vec![Attribute::property(
                "style",
                format!("background-color: {}; color: {};", pal.surface, pal.accent),
            )],
            vec![NodeBlueprint::text(format!("{}%", state.zoom_pct))],
        ));
    }

    let mut center_children = vec![NodeBlueprint::element(
        Tag::Span,
        vec!["text-[12.5px] font-semibold truncate".to_string()],
        vec![
            Attribute::property("data-terminal-window-title", state.title.clone()),
            Attribute::property("style", format!("color: {};", pal.fg)),
        ],
        vec![NodeBlueprint::text(state.title.clone())],
    )];
    center_children.extend(center_pills);

    let on_min: Rc<dyn Fn()> = Rc::new(move || strata::minimize_window(win_id));
    let on_max: Rc<dyn Fn()> = Rc::new(move || strata::toggle_maximize_window(win_id));
    let on_close: Rc<dyn Fn()> = Rc::new(move || strata::close_window(win_id));

    NodeBlueprint::element(
        Tag::Div,
        vec!["h-[38px] px-2.5 flex items-center justify-between gap-2 shrink-0 border-b select-none".to_string()],
        vec![
            Attribute::property("data-terminal-csd-header", "true"),
            Attribute::property(
                "style",
                format!(
                    "background-color: {}; border-color: {}; color: {};",
                    pal.header_bg, pal.border, pal.fg
                ),
            ),
        ],
        vec![
            // Left: New Tab + optional Profile picker
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-1 shrink-0".to_string()],
                vec![],
                left_items,
            ),
            // Center: Draggable live OSC title strip
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex-1 min-w-0 h-full flex items-center justify-center gap-2 px-2 cursor-move".to_string()],
                vec![
                    Attribute::event_listener(EventType::MouseDown, move |e: Event| {
                        if e.button == 0 {
                            strata::begin_window_drag(win_id, e.client_x as f32, e.client_y as f32);
                        }
                    }),
                    Attribute::event_listener(EventType::DblClick, move |e: Event| {
                        e.stop_propagation();
                        strata::toggle_maximize_window(win_id);
                    }),
                ],
                center_children,
            ),
            // Right: dims badge, Find, Hamburger menu, window controls
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-1.5 shrink-0".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["px-1.5 py-0.5 rounded font-mono text-[10.5px] shrink-0".to_string()],
                        vec![Attribute::property(
                            "style",
                            format!("background-color: {}; color: {};", pal.surface, pal.muted),
                        )],
                        vec![NodeBlueprint::text(state.dims.clone())],
                    ),
                    csd_icon_button(
                        pal,
                        "⌕",
                        "Find (Ctrl+Shift+F)",
                        state.find_open,
                        Rc::clone(&actions.on_toggle_find),
                    ),
                    csd_icon_button(
                        pal,
                        "≡",
                        "Menu (F10)",
                        state.menu_open,
                        Rc::clone(&actions.on_toggle_menu),
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["w-[1px] h-[16px] mx-0.5 shrink-0".to_string()],
                        vec![Attribute::property(
                            "style",
                            format!("background-color: {};", pal.border),
                        )],
                        vec![],
                    ),
                    csd_win_button(pal, "−", "Minimize", false, on_min),
                    csd_win_button(pal, "□", "Maximize / Restore", false, on_max),
                    csd_win_button(pal, "×", "Close Window", true, on_close),
                ],
            ),
        ],
    )
}

/// Renders the auto-hiding tab strip (only shown when 2 or more tabs exist).
pub fn render_tab_strip(state: &ChromeState<'_>, actions: &ChromeActions) -> Option<NodeBlueprint> {
    if state.tabs.len() < 2 {
        return None;
    }
    let pal = ChromePalette::from_config(state.config);
    let mut chips = Vec::with_capacity(state.tabs.len() + 1);
    for tab in &state.tabs {
        let tab_id = tab.id;
        let on_sel = Rc::clone(&actions.on_select_tab);
        let on_cls = Rc::clone(&actions.on_close_tab);
        let bg = if tab.active { pal.surface } else { "transparent" };
        let fg = if tab.active { pal.fg } else { pal.muted };
        let border_bottom = if tab.active {
            format!("2px solid {}", pal.accent)
        } else {
            "2px solid transparent".to_string()
        };
        let dot = if tab.alive { "#22c55e" } else { "#64748b" };

        chips.push(NodeBlueprint::element(
            Tag::Div,
            vec!["h-full min-w-[110px] max-w-[240px] flex-1 px-2.5 flex items-center justify-between gap-2 border-r cursor-pointer select-none".to_string()],
            vec![
                Attribute::property(
                    "style",
                    format!(
                        "background-color: {bg}; color: {fg}; border-right-color: {}; border-bottom: {border_bottom};",
                        pal.border
                    ),
                ),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    on_sel(tab_id);
                }),
            ],
            vec![
                NodeBlueprint::element(
                    Tag::Div,
                    vec!["flex items-center gap-1.5 min-w-0 flex-1".to_string()],
                    vec![],
                    vec![
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["w-[6px] h-[6px] rounded-full shrink-0".to_string()],
                            vec![Attribute::property("style", format!("background-color: {dot};"))],
                            vec![],
                        ),
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["text-[11.5px] font-medium truncate".to_string()],
                            vec![],
                            vec![NodeBlueprint::text(tab.title.clone())],
                        ),
                    ],
                ),
                NodeBlueprint::element(
                    Tag::Button,
                    vec!["w-[18px] h-[18px] rounded flex items-center justify-center text-[11px] cursor-pointer shrink-0".to_string()],
                    vec![
                        Attribute::property("title", "Close Tab (Ctrl+Shift+W)"),
                        Attribute::property(
                            "style",
                            format!("color: {}; background-color: transparent;", pal.muted),
                        ),
                        Attribute::event_listener(EventType::Click, move |e: Event| {
                            e.stop_propagation();
                            on_cls(tab_id);
                        }),
                    ],
                    vec![NodeBlueprint::text("×")],
                ),
            ],
        ));
    }

    let on_new = Rc::clone(&actions.on_new_tab_default);
    chips.push(NodeBlueprint::element(
        Tag::Button,
        vec!["w-[30px] h-full flex items-center justify-center text-[14px] cursor-pointer shrink-0".to_string()],
        vec![
            Attribute::property("title", "New Tab"),
            Attribute::property("style", format!("color: {};", pal.muted)),
            Attribute::event_listener(EventType::Click, move |e: Event| {
                e.stop_propagation();
                on_new();
            }),
        ],
        vec![NodeBlueprint::text("+")],
    ));

    Some(NodeBlueprint::element(
        Tag::Div,
        vec!["h-[31px] w-full flex items-center shrink-0 border-b overflow-hidden select-none".to_string()],
        vec![
            Attribute::property("data-terminal-tab-bar", "true"),
            Attribute::property(
                "style",
                format!(
                    "background-color: {}; border-color: {};",
                    pal.tab_bar_bg, pal.border
                ),
            ),
        ],
        chips,
    ))
}

/// Renders the slide-down Find bar (`Ctrl+Shift+F`).
pub fn render_find_bar(state: &ChromeState<'_>, actions: &ChromeActions) -> Option<NodeBlueprint> {
    if !state.find_open {
        return None;
    }
    let pal = ChromePalette::from_config(state.config);
    let count_label = if state.find_query.is_empty() {
        "Type to search".to_string()
    } else if state.find_match_count == 0 {
        "No matches".to_string()
    } else {
        let cur = state.find_active_idx.map(|i| i + 1).unwrap_or(1);
        format!("{cur} / {}", state.find_match_count)
    };

    let on_inp = Rc::clone(&actions.on_find_query_change);
    let on_next_key = Rc::clone(&actions.on_find_next);
    let on_prev_key = Rc::clone(&actions.on_find_prev);
    let on_close_key = Rc::clone(&actions.on_close_find);

    let toggle_btn = |label: &str, title: &str, active: bool, cb: Rc<dyn Fn()>| -> NodeBlueprint {
        let bg = if active { pal.accent_soft } else { pal.surface };
        let fg = if active { pal.accent } else { pal.muted };
        let bd = if active { pal.accent } else { pal.border };
        NodeBlueprint::element(
            Tag::Button,
            vec!["h-[24px] px-2 rounded border text-[11px] font-semibold cursor-pointer select-none shrink-0".to_string()],
            vec![
                Attribute::property("title", title.to_string()),
                Attribute::property(
                    "style",
                    format!("background-color: {bg}; color: {fg}; border-color: {bd};"),
                ),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    cb();
                }),
            ],
            vec![NodeBlueprint::text(label.to_string())],
        )
    };

    Some(NodeBlueprint::element(
        Tag::Div,
        vec!["h-[36px] px-3 flex items-center justify-between gap-2 shrink-0 border-b select-none".to_string()],
        vec![
            Attribute::property("data-terminal-find-bar", "true"),
            Attribute::property(
                "style",
                format!(
                    "background-color: {}; border-color: {}; color: {};",
                    pal.header_bg, pal.border, pal.fg
                ),
            ),
        ],
        vec![
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-2 flex-1 min-w-0".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[11px] font-medium shrink-0".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text("Find:")],
                    ),
                    NodeBlueprint::element(
                        Tag::Input,
                        vec!["h-[24px] flex-1 max-w-[320px] px-2 rounded border text-[12px] outline-none".to_string()],
                        vec![
                            Attribute::property("data-terminal-find-input", "true"),
                            Attribute::property("placeholder", "Search scrollback & screen..."),
                            Attribute::property("value", state.find_query.clone()),
                            Attribute::property(
                                "style",
                                format!(
                                    "background-color: {}; border-color: {}; color: {};",
                                    pal.window_bg, pal.border_strong, pal.fg
                                ),
                            ),
                            Attribute::event_listener(EventType::Input, move |e: Event| {
                                e.stop_propagation();
                                on_inp(e.value);
                            }),
                            Attribute::event_listener(EventType::KeyDown, move |e: Event| {
                                if e.key == "Enter" {
                                    e.prevent_default();
                                    e.stop_propagation();
                                    if e.shift_key {
                                        on_prev_key();
                                    } else {
                                        on_next_key();
                                    }
                                } else if e.key == "Escape" {
                                    e.prevent_default();
                                    e.stop_propagation();
                                    on_close_key();
                                }
                            }),
                        ],
                        vec![],
                    ),
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[11px] font-mono shrink-0".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text(count_label)],
                    ),
                ],
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-1 shrink-0".to_string()],
                vec![],
                vec![
                    toggle_btn(
                        "Aa",
                        "Match Case",
                        state.find_case_sensitive,
                        Rc::clone(&actions.on_toggle_find_case),
                    ),
                    toggle_btn(
                        "W",
                        "Match Whole Word",
                        state.find_whole_word,
                        Rc::clone(&actions.on_toggle_find_whole_word),
                    ),
                    toggle_btn("▲", "Previous Match", false, Rc::clone(&actions.on_find_prev)),
                    toggle_btn("▼", "Next Match", false, Rc::clone(&actions.on_find_next)),
                    toggle_btn("×", "Close Find (Esc)", false, Rc::clone(&actions.on_close_find)),
                ],
            ),
        ],
    ))
}

fn menu_divider(pal: ChromePalette) -> NodeBlueprint {
    NodeBlueprint::element(
        Tag::Div,
        vec!["w-full h-[1px] my-1 shrink-0".to_string()],
        vec![Attribute::property(
            "style",
            format!("background-color: {};", pal.border),
        )],
        vec![],
    )
}

fn menu_row(
    pal: ChromePalette,
    label: &str,
    right_hint: Option<&str>,
    checked: Option<bool>,
    on_click: Rc<dyn Fn()>,
) -> NodeBlueprint {
    let mut right_children = Vec::new();
    if let Some(hint) = right_hint {
        right_children.push(NodeBlueprint::element(
            Tag::Span,
            vec!["text-[11px] font-mono".to_string()],
            vec![Attribute::property("style", format!("color: {};", pal.muted))],
            vec![NodeBlueprint::text(hint.to_string())],
        ));
    }
    if let Some(is_checked) = checked {
        let box_bg = if is_checked { pal.accent } else { pal.surface };
        let box_bd = if is_checked { pal.accent } else { pal.border_strong };
        let mark = if is_checked { "✓" } else { "" };
        right_children.push(NodeBlueprint::element(
            Tag::Span,
            vec!["w-[16px] h-[16px] rounded border flex items-center justify-center text-[11px] font-bold".to_string()],
            vec![Attribute::property(
                "style",
                format!("background-color: {box_bg}; border-color: {box_bd}; color: #0b0e14;"),
            )],
            vec![NodeBlueprint::text(mark)],
        ));
    }
    NodeBlueprint::element(
        Tag::Button,
        vec!["w-full px-3 py-1.5 rounded flex items-center justify-between gap-4 text-[12.5px] cursor-pointer text-left".to_string()],
        vec![
            Attribute::property(
                "style",
                format!("background-color: transparent; color: {};", pal.fg),
            ),
            Attribute::event_listener(EventType::Click, move |e: Event| {
                e.stop_propagation();
                on_click();
            }),
        ],
        vec![
            NodeBlueprint::element(
                Tag::Span,
                vec!["truncate".to_string()],
                vec![],
                vec![NodeBlueprint::text(label.to_string())],
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-2 shrink-0".to_string()],
                vec![],
                right_children,
            ),
        ],
    )
}

/// Renders floating overlays: profile picker, hamburger popover menu, context menu, modals, toast.
pub fn render_overlays(state: &ChromeState<'_>, actions: &ChromeActions) -> Vec<NodeBlueprint> {
    let pal = ChromePalette::from_config(state.config);
    let mut overlays = Vec::new();

    // Backdrop for click-away dismissal of popovers / context menu
    if state.menu_open || state.profile_picker_open || state.context_menu.is_some() {
        let dismiss = Rc::clone(&actions.on_dismiss_overlays);
        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed inset-0 z-30".to_string()],
            vec![
                Attribute::property("style", "background-color: transparent;"),
                Attribute::event_listener(EventType::MouseDown, move |e: Event| {
                    e.stop_propagation();
                    dismiss();
                }),
            ],
            vec![],
        ));
    }

    // Profile picker dropdown (top-left under `▾`)
    if state.profile_picker_open {
        let mut items = Vec::new();
        for prof in &state.config.profiles {
            let pid = prof.id.clone();
            let is_def = prof.id == state.config.default_profile_id;
            let cb = Rc::clone(&actions.on_new_tab_profile);
            items.push(menu_row(
                pal,
                &prof.name,
                if is_def { Some("Default") } else { None },
                None,
                Rc::new(move || cb(pid.clone())),
            ));
        }
        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed top-[42px] left-2.5 z-40 w-[210px] p-1.5 rounded-lg border flex flex-col gap-0.5 select-none".to_string()],
            vec![Attribute::property(
                "style",
                format!(
                    "background-color: {}; border-color: {}; box-shadow: 0 12px 32px rgba(0,0,0,0.45);",
                    pal.popover_bg, pal.border_strong
                ),
            )],
            items,
        ));
    }

    // Hamburger popover menu (top-right under `≡`)
    if state.menu_open {
        let zoom_out = Rc::clone(&actions.on_zoom_out);
        let zoom_reset = Rc::clone(&actions.on_zoom_reset);
        let zoom_in = Rc::clone(&actions.on_zoom_in);
        let zoom_strip = NodeBlueprint::element(
            Tag::Div,
            vec!["w-full h-[30px] mb-1 rounded-md border flex items-center overflow-hidden".to_string()],
            vec![Attribute::property(
                "style",
                format!(
                    "background-color: {}; border-color: {};",
                    pal.surface, pal.border_strong
                ),
            )],
            vec![
                NodeBlueprint::element(
                    Tag::Button,
                    vec!["flex-1 h-full flex items-center justify-center text-[14px] font-semibold cursor-pointer border-r".to_string()],
                    vec![
                        Attribute::property("title", "Zoom Out"),
                        Attribute::property(
                            "style",
                            format!("color: {}; border-color: {};", pal.fg, pal.border),
                        ),
                        Attribute::event_listener(EventType::Click, move |e: Event| {
                            e.stop_propagation();
                            zoom_out();
                        }),
                    ],
                    vec![NodeBlueprint::text("−")],
                ),
                NodeBlueprint::element(
                    Tag::Button,
                    vec!["flex-1 h-full flex items-center justify-center text-[12px] font-mono font-semibold cursor-pointer border-r".to_string()],
                    vec![
                        Attribute::property("title", "Reset Zoom (100%)"),
                        Attribute::property(
                            "style",
                            format!("color: {}; border-color: {};", pal.fg, pal.border),
                        ),
                        Attribute::event_listener(EventType::Click, move |e: Event| {
                            e.stop_propagation();
                            zoom_reset();
                        }),
                    ],
                    vec![NodeBlueprint::text(format!("{}%", state.zoom_pct))],
                ),
                NodeBlueprint::element(
                    Tag::Button,
                    vec!["flex-1 h-full flex items-center justify-center text-[14px] font-semibold cursor-pointer".to_string()],
                    vec![
                        Attribute::property("title", "Zoom In"),
                        Attribute::property("style", format!("color: {};", pal.fg)),
                        Attribute::event_listener(EventType::Click, move |e: Event| {
                            e.stop_propagation();
                            zoom_in();
                        }),
                    ],
                    vec![NodeBlueprint::text("+")],
                ),
            ],
        );

        let mut rows = vec![
            zoom_strip,
            menu_row(
                pal,
                "New Window",
                Some(&state.config.shortcuts.new_window),
                None,
                Rc::clone(&actions.on_new_window),
            ),
            menu_row(
                pal,
                "Full Screen",
                Some(&state.config.shortcuts.fullscreen),
                Some(state.fullscreen),
                Rc::clone(&actions.on_toggle_fullscreen),
            ),
            menu_divider(pal),
            menu_row(
                pal,
                "Read-Only",
                None,
                Some(state.read_only),
                Rc::clone(&actions.on_toggle_read_only),
            ),
            menu_row(
                pal,
                "Advanced",
                Some(if state.advanced_open { "▾" } else { "▸" }),
                None,
                Rc::clone(&actions.on_toggle_advanced),
            ),
        ];

        if state.advanced_open {
            rows.push(NodeBlueprint::element(
                Tag::Div,
                vec!["ml-2 pl-2 my-0.5 border-l flex flex-col gap-0.5".to_string()],
                vec![Attribute::property(
                    "style",
                    format!("border-color: {};", pal.border_strong),
                )],
                vec![
                    menu_row(pal, "Reset", None, None, Rc::clone(&actions.on_soft_reset)),
                    menu_row(
                        pal,
                        "Reset and Clear",
                        Some(&state.config.shortcuts.reset_and_clear),
                        None,
                        Rc::clone(&actions.on_reset_and_clear),
                    ),
                    menu_row(
                        pal,
                        "Copy All Output",
                        None,
                        None,
                        Rc::clone(&actions.on_copy_all),
                    ),
                    menu_row(
                        pal,
                        "Save Contents...",
                        None,
                        None,
                        Rc::clone(&actions.on_save_contents),
                    ),
                ],
            ));
        }

        rows.push(menu_divider(pal));
        rows.push(menu_row(
            pal,
            "Preferences",
            Some(&state.config.shortcuts.preferences),
            None,
            Rc::clone(&actions.on_open_preferences),
        ));
        rows.push(menu_row(
            pal,
            "Help",
            None,
            None,
            Rc::clone(&actions.on_open_help),
        ));
        rows.push(menu_row(
            pal,
            "About",
            None,
            None,
            Rc::clone(&actions.on_open_about),
        ));

        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed top-[42px] right-[88px] z-40 w-[238px] p-2 rounded-lg border flex flex-col gap-0.5 select-none".to_string()],
            vec![
                Attribute::property("data-terminal-hamburger-menu", "true"),
                Attribute::property(
                    "style",
                    format!(
                        "background-color: {}; border-color: {}; box-shadow: 0 14px 36px rgba(0,0,0,0.5);",
                        pal.popover_bg, pal.border_strong
                    ),
                ),
            ],
            rows,
        ));
    }

    // Right-click context menu
    if let Some((cx, cy)) = state.context_menu {
        let left = cx.max(8.0);
        let top = cy.max(42.0);
        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed z-40 w-[216px] p-1.5 rounded-lg border flex flex-col gap-0.5 select-none".to_string()],
            vec![
                Attribute::property("data-terminal-context-menu", "true"),
                Attribute::property(
                    "style",
                    format!(
                        "left: {:.0}px; top: {:.0}px; background-color: {}; border-color: {}; box-shadow: 0 12px 32px rgba(0,0,0,0.48);",
                        left, top, pal.popover_bg, pal.border_strong
                    ),
                ),
            ],
            vec![
                menu_row(
                    pal,
                    "Copy",
                    Some(&state.config.shortcuts.copy),
                    None,
                    Rc::clone(&actions.on_copy_selection_or_visible),
                ),
                menu_row(
                    pal,
                    "Paste",
                    Some(&state.config.shortcuts.paste),
                    None,
                    Rc::clone(&actions.on_paste),
                ),
                menu_row(pal, "Select All", None, None, Rc::clone(&actions.on_select_all)),
                menu_divider(pal),
                menu_row(
                    pal,
                    "Find...",
                    Some(&state.config.shortcuts.find),
                    None,
                    Rc::clone(&actions.on_toggle_find),
                ),
                menu_row(
                    pal,
                    "Read-Only",
                    None,
                    Some(state.read_only),
                    Rc::clone(&actions.on_toggle_read_only),
                ),
                menu_row(
                    pal,
                    "Reset and Clear",
                    None,
                    None,
                    Rc::clone(&actions.on_reset_and_clear),
                ),
                menu_divider(pal),
                menu_row(
                    pal,
                    "New Tab",
                    Some(&state.config.shortcuts.new_tab),
                    None,
                    Rc::clone(&actions.on_new_tab_default),
                ),
                menu_row(
                    pal,
                    "New Window",
                    Some(&state.config.shortcuts.new_window),
                    None,
                    Rc::clone(&actions.on_new_window),
                ),
                menu_row(
                    pal,
                    "Preferences",
                    None,
                    None,
                    Rc::clone(&actions.on_open_preferences),
                ),
            ],
        ));
    }

    // Help modal
    if state.help_open {
        let close_bg = Rc::clone(&actions.on_close_modals);
        let close_btn = Rc::clone(&actions.on_close_modals);
        let rows: Vec<NodeBlueprint> = state
            .config
            .shortcuts
            .entries()
            .into_iter()
            .map(|(_, label, binding)| {
                NodeBlueprint::element(
                    Tag::Div,
                    vec!["flex items-center justify-between py-1 border-b text-[12px]".to_string()],
                    vec![Attribute::property(
                        "style",
                        format!("border-color: {};", pal.border),
                    )],
                    vec![
                        NodeBlueprint::element(
                            Tag::Span,
                            vec![],
                            vec![Attribute::property("style", format!("color: {};", pal.fg))],
                            vec![NodeBlueprint::text(label)],
                        ),
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["px-2 py-0.5 rounded font-mono text-[11px]".to_string()],
                            vec![Attribute::property(
                                "style",
                                format!("background-color: {}; color: {};", pal.surface, pal.accent),
                            )],
                            vec![NodeBlueprint::text(binding)],
                        ),
                    ],
                )
            })
            .collect();

        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed inset-0 z-50 flex items-center justify-center p-4".to_string()],
            vec![
                Attribute::property("style", "background-color: rgba(4, 7, 13, 0.65);"),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    close_bg();
                }),
            ],
            vec![NodeBlueprint::element(
                Tag::Div,
                vec!["w-[440px] max-w-full rounded-xl border p-5 flex flex-col gap-3".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; border-color: {}; color: {};",
                            pal.popover_bg, pal.border_strong, pal.fg
                        ),
                    ),
                    Attribute::event_listener(EventType::Click, |e: Event| {
                        e.stop_propagation();
                    }),
                ],
                vec![
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["flex items-center justify-between".to_string()],
                        vec![],
                        vec![
                            NodeBlueprint::element(
                                Tag::Span,
                                vec!["text-[15px] font-semibold".to_string()],
                                vec![],
                                vec![NodeBlueprint::text("Keyboard Shortcuts & Help")],
                            ),
                            csd_win_button(pal, "×", "Close", true, close_btn),
                        ],
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["flex flex-col".to_string()],
                        vec![],
                        rows,
                    ),
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[11px]".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text(
                            "Tip: Double-click selects a word, triple-click selects a line, and Alt+1..9 switches tabs.",
                        )],
                    ),
                ],
            )],
        ));
    }

    // About modal
    if state.about_open {
        let close_bg = Rc::clone(&actions.on_close_modals);
        let close_btn = Rc::clone(&actions.on_close_modals);
        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed inset-0 z-50 flex items-center justify-center p-4".to_string()],
            vec![
                Attribute::property("style", "background-color: rgba(4, 7, 13, 0.65);"),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    close_bg();
                }),
            ],
            vec![NodeBlueprint::element(
                Tag::Div,
                vec!["w-[380px] max-w-full rounded-xl border p-5 flex flex-col gap-3".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; border-color: {}; color: {};",
                            pal.popover_bg, pal.border_strong, pal.fg
                        ),
                    ),
                    Attribute::event_listener(EventType::Click, |e: Event| {
                        e.stop_propagation();
                    }),
                ],
                vec![
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["flex items-center justify-between".to_string()],
                        vec![],
                        vec![
                            NodeBlueprint::element(
                                Tag::Span,
                                vec!["text-[15px] font-semibold".to_string()],
                                vec![],
                                vec![NodeBlueprint::text("Strata Terminal")],
                            ),
                            csd_win_button(pal, "×", "Close", true, close_btn),
                        ],
                    ),
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12px] font-mono".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.accent))],
                        vec![NodeBlueprint::text(format!(
                            "strata-terminal v{}",
                            env!("CARGO_PKG_VERSION")
                        ))],
                    ),
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12.5px] leading-relaxed".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text(
                            "Full-featured desktop terminal emulator built in pure Rust with Strata UI, native multi-window Preferences, live OSC 0/1/2/7/8/10/11 support, and TrueColor VT100/xterm emulation.",
                        )],
                    ),
                ],
            )],
        ));
    }

    // Transient status toast
    if let Some(ref msg) = state.toast_text {
        overlays.push(NodeBlueprint::element(
            Tag::Div,
            vec!["fixed bottom-3 left-1/2 -translate-x-1/2 z-50 px-3 py-1.5 rounded-lg border text-[11.5px] font-medium pointer-events-none".to_string()],
            vec![Attribute::property(
                "style",
                format!(
                    "background-color: {}; border-color: {}; color: {};",
                    pal.popover_bg, pal.accent, pal.fg
                ),
            )],
            vec![NodeBlueprint::text(msg.clone())],
        ));
    }

    overlays
}
