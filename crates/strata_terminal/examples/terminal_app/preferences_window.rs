//! Native secondary Preferences OS window (`strata::open_window`) sharing live
//! `Signal<TerminalAppConfig>` across all open terminal windows with instant preview
//! and atomic JSON persistence.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use strata::prelude::*;
use strata::runtime::{AppFrameInfo, AppRuntime, FrameOutcome};
use strata_dom::{Attribute, Event, EventType, NodeBlueprint, Tag};
use strata_platform::{KeyCode, PlatformEvent, WindowConfig, WindowDecoration, WindowId};
use strata_terminal::prelude::*;

use crate::chrome::ChromePalette;
use crate::config::{
    format_key_combo, CursorShapePref, NewTabPosition, OpenNewTerminalIn, ShortcutsConfig,
    TerminalAppConfig, TerminalProfileConfig, ThemeVariant,
};

#[derive(Clone, PartialEq, Eq)]
enum PrefSection {
    General,
    Shortcuts,
    Profile(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileSubTab {
    Text,
    Colors,
    Scrolling,
    Command,
}

/// Mutates the shared configuration, persists atomically to disk, and wakes all windows.
pub fn update_config(cfg_sig: &Signal<TerminalAppConfig>, f: impl FnOnce(&mut TerminalAppConfig)) {
    let mut next = cfg_sig.get();
    f(&mut next);
    if let Err(err) = next.save() {
        eprintln!("[strata-terminal] Failed saving config: {err}");
    }
    cfg_sig.set(next);
    strata::notify_all_windows_dirty();
}

/// Opens the native Preferences OS window, or raises/focuses it if already open.
pub fn open_or_focus_preferences(
    config_sig: Signal<TerminalAppConfig>,
    prefs_window_slot: Rc<Cell<Option<WindowId>>>,
) {
    if let Some(existing) = prefs_window_slot.get() {
        strata::focus_window(existing);
        return;
    }

    let section = Signal::new(PrefSection::General);
    let profile_tab = Signal::new(ProfileSubTab::Text);
    let selected_ansi_slot = Signal::new(0usize);
    let rebinding_shortcut: Signal<Option<String>> = Signal::new(None);
    let show_help = Signal::new(false);
    let win_id_cell: Rc<Cell<Option<WindowId>>> = Rc::new(Cell::new(None));

    let cfg_view = config_sig.clone();
    let section_view = section.clone();
    let tab_view = profile_tab.clone();
    let ansi_view = selected_ansi_slot.clone();
    let rebind_view = rebinding_shortcut.clone();
    let help_view = show_help.clone();
    let win_id_view = Rc::clone(&win_id_cell);

    let root = move || -> View {
        let cfg = cfg_view.get();
        let pal = ChromePalette::from_config(&cfg);
        let cur_section = section_view.get();
        let cur_tab = tab_view.get();
        let cur_ansi = ansi_view.get().min(15);
        let active_rebind = rebind_view.get();
        let help_open = help_view.get();
        let win_id = win_id_view.get();

        let header_title = match &cur_section {
            PrefSection::General => "Preferences — General".to_string(),
            PrefSection::Shortcuts => "Preferences — Shortcuts".to_string(),
            PrefSection::Profile(pid) => {
                let p = cfg.profile_by_id(pid);
                format!("Preferences — {}", p.name)
            }
        };

        let header = build_prefs_header(pal, &header_title, win_id, help_view.clone());
        let sidebar = build_sidebar(
            pal,
            &cfg,
            &cur_section,
            cfg_view.clone(),
            section_view.clone(),
            tab_view.clone(),
        );
        let detail = match &cur_section {
            PrefSection::General => build_general_pane(pal, &cfg, cfg_view.clone()),
            PrefSection::Shortcuts => build_shortcuts_pane(
                pal,
                &cfg,
                active_rebind.as_deref(),
                cfg_view.clone(),
                rebind_view.clone(),
            ),
            PrefSection::Profile(pid) => build_profile_pane(
                pal,
                &cfg,
                pid,
                cur_tab,
                cur_ansi,
                cfg_view.clone(),
                section_view.clone(),
                tab_view.clone(),
                ansi_view.clone(),
            ),
        };

        let mut root_children = vec![
            header,
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex-1 min-h-0 flex overflow-hidden".to_string()],
                vec![],
                vec![sidebar, detail],
            ),
        ];

        if help_open {
            let h_close = help_view.clone();
            root_children.push(NodeBlueprint::element(
                Tag::Div,
                vec!["fixed inset-0 z-50 flex items-center justify-center p-4".to_string()],
                vec![
                    Attribute::property("style", "background-color: rgba(4, 7, 13, 0.65);"),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        h_close.set(false);
                    }),
                ],
                vec![NodeBlueprint::element(
                    Tag::Div,
                    vec!["w-[420px] max-w-full rounded-xl border p-5 flex flex-col gap-3".to_string()],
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
                            Tag::Span,
                            vec!["text-[14px] font-semibold".to_string()],
                            vec![],
                            vec![NodeBlueprint::text("Preferences Help")],
                        ),
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["text-[12px] leading-relaxed".to_string()],
                            vec![Attribute::property("style", format!("color: {};", pal.muted))],
                            vec![NodeBlueprint::text(
                                "All changes take effect immediately across every open terminal window and persist automatically to ~/.config/strata-terminal/config.json.",
                            )],
                        ),
                    ],
                )],
            ));
        }

        View {
            root: NodeBlueprint::element(
                Tag::Div,
                vec!["w-full h-full flex flex-col overflow-hidden relative select-none".to_string()],
                vec![
                    Attribute::property("data-terminal-preferences-window", "true"),
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; color: {}; border: 1px solid {};",
                            pal.window_bg, pal.fg, pal.border_strong
                        ),
                    ),
                ],
                root_children,
            ),
        }
    };

    let cfg_ev = config_sig.clone();
    let rebind_ev = rebinding_shortcut.clone();
    let help_ev = show_help.clone();
    let win_ev = Rc::clone(&win_id_cell);
    let event_handler = move |event: &PlatformEvent, _rt: &mut AppRuntime| -> bool {
        if let PlatformEvent::KeyDown { key, modifiers } = event {
            if let Some(target_id) = rebind_ev.get() {
                if *key == KeyCode::Escape {
                    rebind_ev.set(None);
                    return true;
                }
                if let Some(combo) = format_key_combo(*key, *modifiers) {
                    update_config(&cfg_ev, |c| {
                        c.shortcuts.set_by_id(&target_id, combo);
                    });
                    rebind_ev.set(None);
                    return true;
                }
                return true;
            }
            if *key == KeyCode::Escape {
                if help_ev.get() {
                    help_ev.set(false);
                    return true;
                }
                if let Some(id) = win_ev.get() {
                    strata::close_window(id);
                    return true;
                }
            }
        }
        false
    };

    let on_frame = move |_info: AppFrameInfo, _rt: &mut AppRuntime| -> FrameOutcome {
        FrameOutcome::Unchanged
    };

    let slot_close = Rc::clone(&prefs_window_slot);
    let on_close = move || {
        slot_close.set(None);
    };

    let config = WindowConfig {
        title: "Preferences — Strata Terminal".to_string(),
        width: 780,
        height: 540,
        min_width: Some(620),
        min_height: Some(420),
        resizable: true,
        decoration: WindowDecoration::ClientSideDecorations,
        ..WindowConfig::default()
    };

    match strata::open_window(
        config,
        root,
        event_handler,
        Some(Duration::from_millis(33)),
        on_frame,
        on_close,
    ) {
        Ok(id) => {
            win_id_cell.set(Some(id));
            prefs_window_slot.set(Some(id));
            strata::notify_all_windows_dirty();
        }
        Err(err) => {
            eprintln!("[strata-terminal] Failed opening Preferences window: {err}");
        }
    }
}

fn build_prefs_header(
    pal: ChromePalette,
    title: &str,
    win_id: Option<WindowId>,
    help_sig: Signal<bool>,
) -> NodeBlueprint {
    let h_btn = help_sig.clone();
    NodeBlueprint::element(
        Tag::Div,
        vec!["h-[40px] px-3 flex items-center justify-between gap-3 shrink-0 border-b".to_string()],
        vec![Attribute::property(
            "style",
            format!(
                "background-color: {}; border-color: {}; color: {};",
                pal.header_bg, pal.border, pal.fg
            ),
        )],
        vec![
            NodeBlueprint::element(
                Tag::Button,
                vec!["h-[26px] px-2.5 rounded-md border text-[12px] font-medium cursor-pointer shrink-0".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; border-color: {}; color: {};",
                            pal.surface, pal.border, pal.fg
                        ),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        h_btn.set(!h_btn.get());
                    }),
                ],
                vec![NodeBlueprint::text("Help")],
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex-1 h-full flex items-center justify-center cursor-move min-w-0".to_string()],
                vec![Attribute::event_listener(EventType::MouseDown, move |e: Event| {
                    if e.button == 0 {
                        if let Some(id) = win_id {
                            strata::begin_window_drag(id, e.client_x as f32, e.client_y as f32);
                        }
                    }
                })],
                vec![NodeBlueprint::element(
                    Tag::Span,
                    vec!["text-[13px] font-semibold truncate".to_string()],
                    vec![],
                    vec![NodeBlueprint::text(title.to_string())],
                )],
            ),
            NodeBlueprint::element(
                Tag::Button,
                vec!["w-[24px] h-[24px] rounded-full border flex items-center justify-center text-[12px] font-semibold cursor-pointer shrink-0".to_string()],
                vec![
                    Attribute::property("title", "Close Preferences"),
                    Attribute::property(
                        "style",
                        "background-color: rgba(239, 68, 68, 0.16); border-color: rgba(239, 68, 68, 0.35); color: #f87171;",
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        if let Some(id) = win_id {
                            strata::close_window(id);
                        }
                    }),
                ],
                vec![NodeBlueprint::text("×")],
            ),
        ],
    )
}

fn sidebar_item(
    pal: ChromePalette,
    label: &str,
    active: bool,
    badge: Option<&str>,
    on_click: Rc<dyn Fn()>,
) -> NodeBlueprint {
    let bg = if active { pal.accent } else { "transparent" };
    let fg = if active { "#0b0e14" } else { pal.fg };
    let mut children = vec![NodeBlueprint::element(
        Tag::Span,
        vec!["truncate text-[12.5px] font-medium".to_string()],
        vec![],
        vec![NodeBlueprint::text(label.to_string())],
    )];
    if let Some(b) = badge {
        children.push(NodeBlueprint::element(
            Tag::Span,
            vec!["w-[18px] h-[18px] rounded-full border flex items-center justify-center text-[10px] font-bold shrink-0".to_string()],
            vec![Attribute::property(
                "style",
                format!(
                    "border-color: {}; color: {fg};",
                    if active { "#0b0e14" } else { pal.accent }
                ),
            )],
            vec![NodeBlueprint::text(b.to_string())],
        ));
    }
    NodeBlueprint::element(
        Tag::Button,
        vec!["w-full px-3 py-2 flex items-center justify-between gap-2 text-left cursor-pointer".to_string()],
        vec![
            Attribute::property("style", format!("background-color: {bg}; color: {fg};")),
            Attribute::event_listener(EventType::Click, move |e: Event| {
                e.stop_propagation();
                on_click();
            }),
        ],
        children,
    )
}

fn build_sidebar(
    pal: ChromePalette,
    cfg: &TerminalAppConfig,
    cur_section: &PrefSection,
    cfg_sig: Signal<TerminalAppConfig>,
    section_sig: Signal<PrefSection>,
    tab_sig: Signal<ProfileSubTab>,
) -> NodeBlueprint {
    let s_gen = section_sig.clone();
    let s_sc = section_sig.clone();
    let cfg_add = cfg_sig.clone();
    let s_add = section_sig.clone();
    let t_add = tab_sig.clone();

    let mut items = vec![
        NodeBlueprint::element(
            Tag::Div,
            vec!["px-3 pt-3 pb-1.5 text-[11px] font-bold uppercase tracking-wider".to_string()],
            vec![Attribute::property("style", format!("color: {};", pal.muted))],
            vec![NodeBlueprint::text("Global")],
        ),
        sidebar_item(
            pal,
            "General",
            *cur_section == PrefSection::General,
            None,
            Rc::new(move || s_gen.set(PrefSection::General)),
        ),
        sidebar_item(
            pal,
            "Shortcuts",
            *cur_section == PrefSection::Shortcuts,
            None,
            Rc::new(move || s_sc.set(PrefSection::Shortcuts)),
        ),
        NodeBlueprint::element(
            Tag::Div,
            vec!["px-3 pt-4 pb-1.5 flex items-center justify-between".to_string()],
            vec![],
            vec![
                NodeBlueprint::element(
                    Tag::Span,
                    vec!["text-[11px] font-bold uppercase tracking-wider".to_string()],
                    vec![Attribute::property("style", format!("color: {};", pal.muted))],
                    vec![NodeBlueprint::text("Profiles")],
                ),
                NodeBlueprint::element(
                    Tag::Button,
                    vec!["w-[22px] h-[22px] rounded border flex items-center justify-center text-[13px] font-semibold cursor-pointer".to_string()],
                    vec![
                        Attribute::property("title", "Create New Profile"),
                        Attribute::property(
                            "style",
                            format!(
                                "background-color: {}; border-color: {}; color: {};",
                                pal.surface, pal.border, pal.fg
                            ),
                        ),
                        Attribute::event_listener(EventType::Click, move |e: Event| {
                            e.stop_propagation();
                            let mut created_id = String::new();
                            update_config(&cfg_add, |c| {
                                let idx = c.profiles.len() + 1;
                                let id = format!("profile-{idx}");
                                let mut cloned = c.default_profile().clone();
                                cloned.id = id.clone();
                                cloned.name = format!("Profile {idx}");
                                c.profiles.push(cloned);
                                created_id = id;
                            });
                            if !created_id.is_empty() {
                                s_add.set(PrefSection::Profile(created_id));
                                t_add.set(ProfileSubTab::Text);
                            }
                        }),
                    ],
                    vec![NodeBlueprint::text("+")],
                ),
            ],
        ),
    ];

    for prof in &cfg.profiles {
        let pid = prof.id.clone();
        let active = *cur_section == PrefSection::Profile(pid.clone());
        let is_def = prof.id == cfg.default_profile_id;
        let s_p = section_sig.clone();
        items.push(sidebar_item(
            pal,
            &prof.name,
            active,
            if is_def { Some("✓") } else { None },
            Rc::new(move || s_p.set(PrefSection::Profile(pid.clone()))),
        ));
    }

    NodeBlueprint::element(
        Tag::Div,
        vec!["w-[200px] shrink-0 h-full border-r flex flex-col overflow-y-auto".to_string()],
        vec![Attribute::property(
            "style",
            format!(
                "background-color: {}; border-color: {};",
                pal.tab_bar_bg, pal.border
            ),
        )],
        items,
    )
}

fn checkbox_row(
    pal: ChromePalette,
    label: &str,
    checked: bool,
    on_toggle: Rc<dyn Fn()>,
) -> NodeBlueprint {
    let box_bg = if checked { pal.accent } else { pal.surface };
    let box_bd = if checked { pal.accent } else { pal.border_strong };
    NodeBlueprint::element(
        Tag::Button,
        vec!["flex items-center gap-2.5 py-1.5 text-left cursor-pointer".to_string()],
        vec![
            Attribute::property("style", format!("background-color: transparent; color: {};", pal.fg)),
            Attribute::event_listener(EventType::Click, move |e: Event| {
                e.stop_propagation();
                on_toggle();
            }),
        ],
        vec![
            NodeBlueprint::element(
                Tag::Span,
                vec!["w-[16px] h-[16px] rounded border flex items-center justify-center text-[11px] font-bold shrink-0".to_string()],
                vec![Attribute::property(
                    "style",
                    format!("background-color: {box_bg}; border-color: {box_bd}; color: #0b0e14;"),
                )],
                vec![NodeBlueprint::text(if checked { "✓" } else { "" })],
            ),
            NodeBlueprint::element(
                Tag::Span,
                vec!["text-[12.5px]".to_string()],
                vec![],
                vec![NodeBlueprint::text(label.to_string())],
            ),
        ],
    )
}

fn segmented_row<T: Copy + PartialEq + 'static>(
    pal: ChromePalette,
    label: &str,
    current: T,
    choices: &[(T, &'static str)],
    on_pick: Rc<dyn Fn(T)>,
) -> NodeBlueprint {
    let mut buttons = Vec::new();
    for &(val, txt) in choices {
        let active = val == current;
        let bg = if active { pal.accent_soft } else { pal.surface };
        let bd = if active { pal.accent } else { pal.border };
        let fg = if active { pal.accent } else { pal.fg };
        let cb = Rc::clone(&on_pick);
        buttons.push(NodeBlueprint::element(
            Tag::Button,
            vec!["h-[28px] px-3 rounded-md border text-[12px] font-medium cursor-pointer".to_string()],
            vec![
                Attribute::property(
                    "style",
                    format!("background-color: {bg}; border-color: {bd}; color: {fg};"),
                ),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    cb(val);
                }),
            ],
            vec![NodeBlueprint::text(txt)],
        ));
    }

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex items-center justify-between gap-4 py-2".to_string()],
        vec![],
        vec![
            NodeBlueprint::element(
                Tag::Span,
                vec!["text-[12.5px] shrink-0".to_string()],
                vec![Attribute::property("style", format!("color: {};", pal.fg))],
                vec![NodeBlueprint::text(label.to_string())],
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-1.5 flex-wrap".to_string()],
                vec![],
                buttons,
            ),
        ],
    )
}

fn build_general_pane(
    pal: ChromePalette,
    cfg: &TerminalAppConfig,
    cfg_sig: Signal<TerminalAppConfig>,
) -> NodeBlueprint {
    let c1 = cfg_sig.clone();
    let c2 = cfg_sig.clone();
    let c3 = cfg_sig.clone();
    let c4 = cfg_sig.clone();
    let c5 = cfg_sig.clone();
    let c6 = cfg_sig.clone();

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-w-0 h-full p-6 flex flex-col gap-2 overflow-y-auto".to_string()],
        vec![],
        vec![
            checkbox_row(
                pal,
                "Enable mnemonics (such as Alt+F to open menus)",
                cfg.global.enable_mnemonics,
                Rc::new(move || {
                    update_config(&c1, |c| {
                        c.global.enable_mnemonics = !c.global.enable_mnemonics;
                    });
                }),
            ),
            checkbox_row(
                pal,
                "Enable the menu accelerator key (F10 by default)",
                cfg.global.enable_menu_accelerator,
                Rc::new(move || {
                    update_config(&c2, |c| {
                        c.global.enable_menu_accelerator = !c.global.enable_menu_accelerator;
                    });
                }),
            ),
            checkbox_row(
                pal,
                "Show scrollback scrollbar",
                cfg.global.show_scrollbar,
                Rc::new(move || {
                    update_config(&c3, |c| {
                        c.global.show_scrollbar = !c.global.show_scrollbar;
                    });
                }),
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["w-full h-[1px] my-2".to_string()],
                vec![Attribute::property(
                    "style",
                    format!("background-color: {};", pal.border),
                )],
                vec![],
            ),
            segmented_row(
                pal,
                "Theme variant:",
                cfg.global.theme_variant,
                &[
                    (ThemeVariant::Dark, ThemeVariant::Dark.label()),
                    (ThemeVariant::Light, ThemeVariant::Light.label()),
                    (ThemeVariant::System, ThemeVariant::System.label()),
                ],
                Rc::new(move |v| {
                    update_config(&c4, |c| c.global.theme_variant = v);
                }),
            ),
            segmented_row(
                pal,
                "Open new terminals in:",
                cfg.global.open_new_terminals_in,
                &[
                    (OpenNewTerminalIn::Tab, OpenNewTerminalIn::Tab.label()),
                    (OpenNewTerminalIn::Window, OpenNewTerminalIn::Window.label()),
                ],
                Rc::new(move |v| {
                    update_config(&c5, |c| c.global.open_new_terminals_in = v);
                }),
            ),
            segmented_row(
                pal,
                "New tab position:",
                cfg.global.new_tab_position,
                &[
                    (NewTabPosition::Last, NewTabPosition::Last.label()),
                    (
                        NewTabPosition::NextToCurrent,
                        NewTabPosition::NextToCurrent.label(),
                    ),
                ],
                Rc::new(move |v| {
                    update_config(&c6, |c| c.global.new_tab_position = v);
                }),
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["mt-4 p-3 rounded-lg border text-[11.5px] font-mono".to_string()],
                vec![Attribute::property(
                    "style",
                    format!(
                        "background-color: {}; border-color: {}; color: {};",
                        pal.surface, pal.border, pal.muted
                    ),
                )],
                vec![NodeBlueprint::text(format!(
                    "Config file: {}",
                    TerminalAppConfig::config_path().display()
                ))],
            ),
        ],
    )
}

fn build_shortcuts_pane(
    pal: ChromePalette,
    cfg: &TerminalAppConfig,
    active_rebind: Option<&str>,
    cfg_sig: Signal<TerminalAppConfig>,
    rebind_sig: Signal<Option<String>>,
) -> NodeBlueprint {
    let mut rows = Vec::new();
    for (id, label, binding) in cfg.shortcuts.entries() {
        let listening = active_rebind == Some(id);
        let r_sig = rebind_sig.clone();
        let id_owned = id.to_string();
        let btn_bg = if listening { pal.accent } else { pal.surface };
        let btn_fg = if listening { "#0b0e14" } else { pal.accent };
        let btn_bd = if listening { pal.accent } else { pal.border };
        let btn_txt = if listening {
            "Press keys... (Esc cancels)".to_string()
        } else {
            binding
        };

        rows.push(NodeBlueprint::element(
            Tag::Div,
            vec!["flex items-center justify-between py-2 border-b".to_string()],
            vec![Attribute::property(
                "style",
                format!("border-color: {};", pal.border),
            )],
            vec![
                NodeBlueprint::element(
                    Tag::Span,
                    vec!["text-[12.5px]".to_string()],
                    vec![Attribute::property("style", format!("color: {};", pal.fg))],
                    vec![NodeBlueprint::text(label)],
                ),
                NodeBlueprint::element(
                    Tag::Button,
                    vec!["h-[26px] px-2.5 rounded border font-mono text-[11.5px] cursor-pointer".to_string()],
                    vec![
                        Attribute::property(
                            "style",
                            format!(
                                "background-color: {btn_bg}; border-color: {btn_bd}; color: {btn_fg};"
                            ),
                        ),
                        Attribute::event_listener(EventType::Click, move |e: Event| {
                            e.stop_propagation();
                            if r_sig.get().as_deref() == Some(id_owned.as_str()) {
                                r_sig.set(None);
                            } else {
                                r_sig.set(Some(id_owned.clone()));
                            }
                        }),
                    ],
                    vec![NodeBlueprint::text(btn_txt)],
                ),
            ],
        ));
    }

    let c_reset = cfg_sig.clone();
    let r_reset = rebind_sig.clone();
    rows.push(NodeBlueprint::element(
        Tag::Div,
        vec!["pt-4 flex items-center justify-between".to_string()],
        vec![],
        vec![
            NodeBlueprint::element(
                Tag::Span,
                vec!["text-[11.5px]".to_string()],
                vec![Attribute::property("style", format!("color: {};", pal.muted))],
                vec![NodeBlueprint::text(
                    "Click any shortcut badge, then press the new key combination.",
                )],
            ),
            NodeBlueprint::element(
                Tag::Button,
                vec!["h-[28px] px-3 rounded-md border text-[12px] font-medium cursor-pointer".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; border-color: {}; color: {};",
                            pal.surface, pal.border_strong, pal.fg
                        ),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        r_reset.set(None);
                        update_config(&c_reset, |c| c.shortcuts = ShortcutsConfig::default());
                    }),
                ],
                vec![NodeBlueprint::text("Reset Defaults")],
            ),
        ],
    ));

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-w-0 h-full p-6 flex flex-col overflow-y-auto".to_string()],
        vec![],
        rows,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_profile_pane(
    pal: ChromePalette,
    cfg: &TerminalAppConfig,
    profile_id: &str,
    cur_tab: ProfileSubTab,
    cur_ansi: usize,
    cfg_sig: Signal<TerminalAppConfig>,
    section_sig: Signal<PrefSection>,
    tab_sig: Signal<ProfileSubTab>,
    ansi_sig: Signal<usize>,
) -> NodeBlueprint {
    let prof = cfg.profile_by_id(profile_id).clone();
    let pid = prof.id.clone();
    let is_default = cfg.default_profile_id == pid;
    let can_delete = cfg.profiles.len() > 1;

    // Profile name + default/delete bar
    let pid_rename = pid.clone();
    let c_rename = cfg_sig.clone();
    let pid_def = pid.clone();
    let c_def = cfg_sig.clone();
    let pid_del = pid.clone();
    let c_del = cfg_sig.clone();
    let s_del = section_sig.clone();

    let mut top_actions = Vec::new();
    if !is_default {
        top_actions.push(NodeBlueprint::element(
            Tag::Button,
            vec!["h-[26px] px-2.5 rounded-md border text-[11.5px] font-medium cursor-pointer".to_string()],
            vec![
                Attribute::property(
                    "style",
                    format!(
                        "background-color: {}; border-color: {}; color: {};",
                        pal.accent_soft, pal.accent, pal.accent
                    ),
                ),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    let target = pid_def.clone();
                    update_config(&c_def, |c| c.default_profile_id = target);
                }),
            ],
            vec![NodeBlueprint::text("Set as Default")],
        ));
    } else {
        top_actions.push(NodeBlueprint::element(
            Tag::Span,
            vec!["px-2 py-0.5 rounded text-[11px] font-semibold".to_string()],
            vec![Attribute::property(
                "style",
                format!("background-color: {}; color: {};", pal.accent_soft, pal.accent),
            )],
            vec![NodeBlueprint::text("Default Profile")],
        ));
    }
    if can_delete {
        top_actions.push(NodeBlueprint::element(
            Tag::Button,
            vec!["h-[26px] px-2.5 rounded-md border text-[11.5px] font-medium cursor-pointer".to_string()],
            vec![
                Attribute::property(
                    "style",
                    "background-color: rgba(239, 68, 68, 0.14); border-color: rgba(239, 68, 68, 0.35); color: #f87171;",
                ),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    let target = pid_del.clone();
                    let mut fallback = String::new();
                    update_config(&c_del, |c| {
                        if c.profiles.len() > 1 {
                            c.profiles.retain(|p| p.id != target);
                            if c.default_profile_id == target {
                                c.default_profile_id = c.profiles[0].id.clone();
                            }
                            fallback = c.profiles[0].id.clone();
                        }
                    });
                    if !fallback.is_empty() {
                        s_del.set(PrefSection::Profile(fallback));
                    }
                }),
            ],
            vec![NodeBlueprint::text("Delete")],
        ));
    }

    let profile_header = NodeBlueprint::element(
        Tag::Div,
        vec!["px-5 pt-4 pb-3 flex items-center justify-between gap-3 border-b shrink-0".to_string()],
        vec![Attribute::property(
            "style",
            format!("border-color: {};", pal.border),
        )],
        vec![
            NodeBlueprint::element(
                Tag::Input,
                vec!["h-[28px] w-[220px] px-2.5 rounded-md border text-[12.5px] font-semibold outline-none".to_string()],
                vec![
                    Attribute::property("value", prof.name.clone()),
                    Attribute::property(
                        "style",
                        format!(
                            "background-color: {}; border-color: {}; color: {};",
                            pal.surface, pal.border_strong, pal.fg
                        ),
                    ),
                    Attribute::event_listener(EventType::Input, move |e: Event| {
                        let target = pid_rename.clone();
                        let next_name = e.value;
                        if !next_name.trim().is_empty() {
                            update_config(&c_rename, |c| {
                                if let Some(p) = c.profiles.iter_mut().find(|p| p.id == target) {
                                    p.name = next_name;
                                }
                            });
                        }
                    }),
                ],
                vec![],
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center gap-2 shrink-0".to_string()],
                vec![],
                top_actions,
            ),
        ],
    );

    // Sub-tabs strip: Text | Colors | Scrolling | Command
    let subtab_defs = [
        (ProfileSubTab::Text, "Text"),
        (ProfileSubTab::Colors, "Colors"),
        (ProfileSubTab::Scrolling, "Scrolling"),
        (ProfileSubTab::Command, "Command"),
    ];
    let subtabs: Vec<NodeBlueprint> = subtab_defs
        .into_iter()
        .map(|(st, lbl)| {
            let active = st == cur_tab;
            let t_sig = tab_sig.clone();
            let fg = if active { pal.accent } else { pal.muted };
            let bb = if active {
                format!("2px solid {}", pal.accent)
            } else {
                "2px solid transparent".to_string()
            };
            NodeBlueprint::element(
                Tag::Button,
                vec!["px-4 py-2 text-[12.5px] font-medium cursor-pointer".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!("background-color: transparent; color: {fg}; border-bottom: {bb};"),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        t_sig.set(st);
                    }),
                ],
                vec![NodeBlueprint::text(lbl)],
            )
        })
        .collect();

    let subtab_bar = NodeBlueprint::element(
        Tag::Div,
        vec!["px-3 flex items-center gap-1 border-b shrink-0".to_string()],
        vec![Attribute::property(
            "style",
            format!("border-color: {};", pal.border),
        )],
        subtabs,
    );

    let body = match cur_tab {
        ProfileSubTab::Text => build_profile_text_tab(pal, &prof, cfg_sig.clone()),
        ProfileSubTab::Colors => {
            build_profile_colors_tab(pal, &prof, cur_ansi, cfg_sig.clone(), ansi_sig.clone())
        }
        ProfileSubTab::Scrolling => build_profile_scrolling_tab(pal, &prof, cfg_sig.clone()),
        ProfileSubTab::Command => build_profile_command_tab(pal, &prof, cfg_sig.clone()),
    };

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-w-0 h-full flex flex-col overflow-hidden".to_string()],
        vec![],
        vec![profile_header, subtab_bar, body],
    )
}

fn mutate_profile(
    cfg_sig: &Signal<TerminalAppConfig>,
    pid: &str,
    f: impl FnOnce(&mut TerminalProfileConfig),
) {
    update_config(cfg_sig, |c| {
        if let Some(p) = c.profiles.iter_mut().find(|p| p.id == pid) {
            f(p);
        }
    });
}

fn build_profile_text_tab(
    pal: ChromePalette,
    prof: &TerminalProfileConfig,
    cfg_sig: Signal<TerminalAppConfig>,
) -> NodeBlueprint {
    let pid_ff = prof.id.clone();
    let c_ff = cfg_sig.clone();

    let font_presets = [
        "JetBrains Mono, DejaVu Sans Mono, monospace",
        "DejaVu Sans Mono, monospace",
        "Ubuntu Mono, monospace",
        "Fira Code, monospace",
        "monospace",
    ];
    let preset_chips: Vec<NodeBlueprint> = font_presets
        .into_iter()
        .map(|ff| {
            let active = prof.font_family == ff;
            let label = ff.split(',').next().unwrap_or(ff);
            let pid_p = prof.id.clone();
            let c_p = cfg_sig.clone();
            let bg = if active { pal.accent_soft } else { pal.surface };
            let bd = if active { pal.accent } else { pal.border };
            let fg = if active { pal.accent } else { pal.fg };
            NodeBlueprint::element(
                Tag::Button,
                vec!["px-2.5 py-1 rounded border text-[11.5px] cursor-pointer".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!("background-color: {bg}; border-color: {bd}; color: {fg};"),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        mutate_profile(&c_p, &pid_p, |p| p.font_family = ff.to_string());
                    }),
                ],
                vec![NodeBlueprint::text(label)],
            )
        })
        .collect();

    let stepper = |label: &str,
                   value_txt: String,
                   on_dec: Rc<dyn Fn()>,
                   on_inc: Rc<dyn Fn()>|
     -> NodeBlueprint {
        NodeBlueprint::element(
            Tag::Div,
            vec!["flex items-center justify-between py-2".to_string()],
            vec![],
            vec![
                NodeBlueprint::element(
                    Tag::Span,
                    vec!["text-[12.5px]".to_string()],
                    vec![Attribute::property("style", format!("color: {};", pal.fg))],
                    vec![NodeBlueprint::text(label.to_string())],
                ),
                NodeBlueprint::element(
                    Tag::Div,
                    vec!["flex items-center gap-2".to_string()],
                    vec![],
                    vec![
                        NodeBlueprint::element(
                            Tag::Button,
                            vec!["w-[28px] h-[28px] rounded border text-[14px] font-semibold cursor-pointer".to_string()],
                            vec![
                                Attribute::property(
                                    "style",
                                    format!(
                                        "background-color: {}; border-color: {}; color: {};",
                                        pal.surface, pal.border_strong, pal.fg
                                    ),
                                ),
                                Attribute::event_listener(EventType::Click, move |e: Event| {
                                    e.stop_propagation();
                                    on_dec();
                                }),
                            ],
                            vec![NodeBlueprint::text("−")],
                        ),
                        NodeBlueprint::element(
                            Tag::Span,
                            vec!["w-[64px] text-center font-mono text-[12px]".to_string()],
                            vec![Attribute::property("style", format!("color: {};", pal.fg))],
                            vec![NodeBlueprint::text(value_txt)],
                        ),
                        NodeBlueprint::element(
                            Tag::Button,
                            vec!["w-[28px] h-[28px] rounded border text-[14px] font-semibold cursor-pointer".to_string()],
                            vec![
                                Attribute::property(
                                    "style",
                                    format!(
                                        "background-color: {}; border-color: {}; color: {};",
                                        pal.surface, pal.border_strong, pal.fg
                                    ),
                                ),
                                Attribute::event_listener(EventType::Click, move |e: Event| {
                                    e.stop_propagation();
                                    on_inc();
                                }),
                            ],
                            vec![NodeBlueprint::text("+")],
                        ),
                    ],
                ),
            ],
        )
    };

    let pid_fdec = prof.id.clone();
    let c_fdec = cfg_sig.clone();
    let pid_finc = prof.id.clone();
    let c_finc = cfg_sig.clone();

    let pid_ldec = prof.id.clone();
    let c_ldec = cfg_sig.clone();
    let pid_linc = prof.id.clone();
    let c_linc = cfg_sig.clone();

    let pid_cur = prof.id.clone();
    let c_cur = cfg_sig.clone();

    let pid_blk = prof.id.clone();
    let c_blk = cfg_sig.clone();

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-h-0 p-5 flex flex-col gap-3 overflow-y-auto".to_string()],
        vec![],
        vec![
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex flex-col gap-1.5".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12px] font-medium".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text("Font Family")],
                    ),
                    NodeBlueprint::element(
                        Tag::Input,
                        vec!["h-[30px] px-2.5 rounded-md border font-mono text-[12px] outline-none".to_string()],
                        vec![
                            Attribute::property("value", prof.font_family.clone()),
                            Attribute::property(
                                "style",
                                format!(
                                    "background-color: {}; border-color: {}; color: {};",
                                    pal.surface, pal.border_strong, pal.fg
                                ),
                            ),
                            Attribute::event_listener(EventType::Input, move |e: Event| {
                                mutate_profile(&c_ff, &pid_ff, |p| p.font_family = e.value);
                            }),
                        ],
                        vec![],
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["flex items-center gap-1.5 flex-wrap pt-1".to_string()],
                        vec![],
                        preset_chips,
                    ),
                ],
            ),
            stepper(
                "Font size:",
                format!("{:.1} px", prof.font_size),
                Rc::new(move || {
                    mutate_profile(&c_fdec, &pid_fdec, |p| {
                        p.font_size = (p.font_size - 0.5).clamp(9.0, 28.0);
                    });
                }),
                Rc::new(move || {
                    mutate_profile(&c_finc, &pid_finc, |p| {
                        p.font_size = (p.font_size + 0.5).clamp(9.0, 28.0);
                    });
                }),
            ),
            stepper(
                "Line spacing:",
                format!("{:.2}×", prof.line_height_scale),
                Rc::new(move || {
                    mutate_profile(&c_ldec, &pid_ldec, |p| {
                        p.line_height_scale = (p.line_height_scale - 0.05).clamp(1.10, 2.00);
                    });
                }),
                Rc::new(move || {
                    mutate_profile(&c_linc, &pid_linc, |p| {
                        p.line_height_scale = (p.line_height_scale + 0.05).clamp(1.10, 2.00);
                    });
                }),
            ),
            segmented_row(
                pal,
                "Cursor shape:",
                prof.cursor_shape,
                &[
                    (CursorShapePref::Block, CursorShapePref::Block.label()),
                    (CursorShapePref::IBeam, CursorShapePref::IBeam.label()),
                    (
                        CursorShapePref::Underline,
                        CursorShapePref::Underline.label(),
                    ),
                ],
                Rc::new(move |shape| {
                    mutate_profile(&c_cur, &pid_cur, |p| p.cursor_shape = shape);
                }),
            ),
            checkbox_row(
                pal,
                "Cursor blinking",
                prof.cursor_blink,
                Rc::new(move || {
                    mutate_profile(&c_blk, &pid_blk, |p| p.cursor_blink = !p.cursor_blink);
                }),
            ),
        ],
    )
}

fn build_profile_colors_tab(
    pal: ChromePalette,
    prof: &TerminalProfileConfig,
    cur_ansi: usize,
    cfg_sig: Signal<TerminalAppConfig>,
    ansi_sig: Signal<usize>,
) -> NodeBlueprint {
    // 8 Built-in Theme Presets
    let preset_cards: Vec<NodeBlueprint> = BUILTIN_THEME_PRESETS
        .into_iter()
        .map(|preset_id| {
            let active = !prof.use_custom_colors && prof.theme_preset == preset_id;
            let t = TerminalTheme::from_preset(preset_id).unwrap_or_default();
            let label = TerminalTheme::preset_label(preset_id);
            let pid_p = prof.id.clone();
            let c_p = cfg_sig.clone();
            let bd = if active { pal.accent } else { pal.border };
            let bg = if active { pal.accent_soft } else { pal.surface };
            NodeBlueprint::element(
                Tag::Button,
                vec!["px-2.5 py-2 rounded-lg border flex items-center justify-between gap-2 cursor-pointer".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!("background-color: {bg}; border-color: {bd}; color: {};", pal.fg),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        mutate_profile(&c_p, &pid_p, |p| p.apply_preset(preset_id));
                    }),
                ],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[11.5px] font-medium truncate".to_string()],
                        vec![],
                        vec![NodeBlueprint::text(label)],
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["flex items-center gap-1 shrink-0".to_string()],
                        vec![],
                        vec![
                            NodeBlueprint::element(
                                Tag::Span,
                                vec!["w-[12px] h-[12px] rounded-full border".to_string()],
                                vec![Attribute::property(
                                    "style",
                                    format!("background-color: {}; border-color: {};", t.background, pal.border_strong),
                                )],
                                vec![],
                            ),
                            NodeBlueprint::element(
                                Tag::Span,
                                vec!["w-[12px] h-[12px] rounded-full".to_string()],
                                vec![Attribute::property(
                                    "style",
                                    format!("background-color: {};", t.foreground),
                                )],
                                vec![],
                            ),
                            NodeBlueprint::element(
                                Tag::Span,
                                vec!["w-[12px] h-[12px] rounded-full".to_string()],
                                vec![Attribute::property(
                                    "style",
                                    format!("background-color: {};", t.cursor),
                                )],
                                vec![],
                            ),
                        ],
                    ),
                ],
            )
        })
        .collect();

    let color_field = |label: &str, value: String, on_change: Rc<dyn Fn(String)>| -> NodeBlueprint {
        NodeBlueprint::element(
            Tag::Div,
            vec!["flex items-center gap-2".to_string()],
            vec![],
            vec![
                NodeBlueprint::element(
                    Tag::Span,
                    vec!["w-[18px] h-[18px] rounded border shrink-0".to_string()],
                    vec![Attribute::property(
                        "style",
                        format!("background-color: {value}; border-color: {};", pal.border_strong),
                    )],
                    vec![],
                ),
                NodeBlueprint::element(
                    Tag::Span,
                    vec!["w-[86px] text-[12px]".to_string()],
                    vec![Attribute::property("style", format!("color: {};", pal.muted))],
                    vec![NodeBlueprint::text(label.to_string())],
                ),
                NodeBlueprint::element(
                    Tag::Input,
                    vec!["h-[26px] w-[110px] px-2 rounded border font-mono text-[11.5px] outline-none".to_string()],
                    vec![
                        Attribute::property("value", value),
                        Attribute::property(
                            "style",
                            format!(
                                "background-color: {}; border-color: {}; color: {};",
                                pal.surface, pal.border_strong, pal.fg
                            ),
                        ),
                        Attribute::event_listener(EventType::Input, move |e: Event| {
                            on_change(e.value);
                        }),
                    ],
                    vec![],
                ),
            ],
        )
    };

    let pid_bb = prof.id.clone();
    let c_bb = cfg_sig.clone();

    let pid_fg = prof.id.clone();
    let c_fg = cfg_sig.clone();
    let pid_bg = prof.id.clone();
    let c_bg = cfg_sig.clone();
    let pid_cu = prof.id.clone();
    let c_cu = cfg_sig.clone();

    // 16-color ANSI palette grid (2 rows of 8)
    let mut ansi_swatches = Vec::with_capacity(16);
    for idx in 0..16 {
        let hex = prof.ansi16[idx].clone();
        let selected = idx == cur_ansi;
        let a_sig = ansi_sig.clone();
        let ring = if selected {
            format!("2px solid {}", pal.accent)
        } else {
            format!("1px solid {}", pal.border_strong)
        };
        ansi_swatches.push(NodeBlueprint::element(
            Tag::Button,
            vec!["w-[28px] h-[24px] rounded cursor-pointer".to_string()],
            vec![
                Attribute::property("title", format!("ANSI {idx}: {hex}")),
                Attribute::property(
                    "style",
                    format!("background-color: {hex}; border: {ring};"),
                ),
                Attribute::event_listener(EventType::Click, move |e: Event| {
                    e.stop_propagation();
                    a_sig.set(idx);
                }),
            ],
            vec![],
        ));
    }

    let pid_ansi = prof.id.clone();
    let c_ansi = cfg_sig.clone();
    let ansi_hex = prof.ansi16[cur_ansi].clone();

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-h-0 p-5 flex flex-col gap-4 overflow-y-auto".to_string()],
        vec![],
        vec![
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex flex-col gap-2".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12px] font-medium".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text("Built-in Schemes")],
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["grid grid-cols-2 gap-2".to_string()],
                        vec![],
                        preset_cards,
                    ),
                ],
            ),
            checkbox_row(
                pal,
                "Show bold text in bright colors",
                prof.bold_is_bright,
                Rc::new(move || {
                    mutate_profile(&c_bb, &pid_bb, |p| p.bold_is_bright = !p.bold_is_bright);
                }),
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex flex-col gap-2".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12px] font-medium".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text("Custom Foreground / Background / Cursor")],
                    ),
                    color_field(
                        "Foreground:",
                        prof.fg_hex.clone(),
                        Rc::new(move |val| {
                            mutate_profile(&c_fg, &pid_fg, |p| {
                                p.use_custom_colors = true;
                                p.fg_hex = val;
                            });
                        }),
                    ),
                    color_field(
                        "Background:",
                        prof.bg_hex.clone(),
                        Rc::new(move |val| {
                            mutate_profile(&c_bg, &pid_bg, |p| {
                                p.use_custom_colors = true;
                                p.bg_hex = val;
                            });
                        }),
                    ),
                    color_field(
                        "Cursor:",
                        prof.cursor_hex.clone(),
                        Rc::new(move |val| {
                            mutate_profile(&c_cu, &pid_cu, |p| {
                                p.use_custom_colors = true;
                                p.cursor_hex = val;
                            });
                        }),
                    ),
                ],
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex flex-col gap-2".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12px] font-medium".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text("16-Color ANSI Palette (click a slot to edit)")],
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["grid grid-cols-8 gap-1.5 w-fit".to_string()],
                        vec![],
                        ansi_swatches,
                    ),
                    color_field(
                        &format!("ANSI[{cur_ansi}]:"),
                        ansi_hex,
                        Rc::new(move |val| {
                            mutate_profile(&c_ansi, &pid_ansi, |p| {
                                p.use_custom_colors = true;
                                p.ansi16[cur_ansi] = val;
                            });
                        }),
                    ),
                ],
            ),
        ],
    )
}

fn build_profile_scrolling_tab(
    pal: ChromePalette,
    prof: &TerminalProfileConfig,
    cfg_sig: Signal<TerminalAppConfig>,
) -> NodeBlueprint {
    let pid_unlim = prof.id.clone();
    let c_unlim = cfg_sig.clone();
    let pid_out = prof.id.clone();
    let c_out = cfg_sig.clone();
    let pid_key = prof.id.clone();
    let c_key = cfg_sig.clone();
    let pid_bell = prof.id.clone();
    let c_bell = cfg_sig.clone();

    let cap_choices: Vec<NodeBlueprint> = [1000usize, 3000, 10_000, 50_000]
        .into_iter()
        .map(|n| {
            let active = !prof.unlimited_scrollback && prof.scrollback_lines == n;
            let pid_n = prof.id.clone();
            let c_n = cfg_sig.clone();
            let bg = if active { pal.accent_soft } else { pal.surface };
            let bd = if active { pal.accent } else { pal.border };
            let fg = if active { pal.accent } else { pal.fg };
            NodeBlueprint::element(
                Tag::Button,
                vec!["h-[26px] px-2.5 rounded border font-mono text-[11.5px] cursor-pointer".to_string()],
                vec![
                    Attribute::property(
                        "style",
                        format!("background-color: {bg}; border-color: {bd}; color: {fg};"),
                    ),
                    Attribute::event_listener(EventType::Click, move |e: Event| {
                        e.stop_propagation();
                        mutate_profile(&c_n, &pid_n, |p| {
                            p.unlimited_scrollback = false;
                            p.scrollback_lines = n;
                        });
                    }),
                ],
                vec![NodeBlueprint::text(format!("{n}"))],
            )
        })
        .collect();

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-h-0 p-5 flex flex-col gap-3 overflow-y-auto".to_string()],
        vec![],
        vec![
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex items-center justify-between gap-3 py-1".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12.5px]".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.fg))],
                        vec![NodeBlueprint::text("Limit scrollback to lines:")],
                    ),
                    NodeBlueprint::element(
                        Tag::Div,
                        vec!["flex items-center gap-1.5".to_string()],
                        vec![],
                        cap_choices,
                    ),
                ],
            ),
            checkbox_row(
                pal,
                "Unlimited scrollback (100,000-line ring cap)",
                prof.unlimited_scrollback,
                Rc::new(move || {
                    mutate_profile(&c_unlim, &pid_unlim, |p| {
                        p.unlimited_scrollback = !p.unlimited_scrollback;
                    });
                }),
            ),
            checkbox_row(
                pal,
                "Scroll on output",
                prof.scroll_on_output,
                Rc::new(move || {
                    mutate_profile(&c_out, &pid_out, |p| {
                        p.scroll_on_output = !p.scroll_on_output;
                    });
                }),
            ),
            checkbox_row(
                pal,
                "Scroll on keystroke",
                prof.scroll_on_keystroke,
                Rc::new(move || {
                    mutate_profile(&c_key, &pid_key, |p| {
                        p.scroll_on_keystroke = !p.scroll_on_keystroke;
                    });
                }),
            ),
            checkbox_row(
                pal,
                "Visual terminal bell flash",
                prof.visual_bell,
                Rc::new(move || {
                    mutate_profile(&c_bell, &pid_bell, |p| p.visual_bell = !p.visual_bell);
                }),
            ),
        ],
    )
}

fn build_profile_command_tab(
    pal: ChromePalette,
    prof: &TerminalProfileConfig,
    cfg_sig: Signal<TerminalAppConfig>,
) -> NodeBlueprint {
    let pid_cmd = prof.id.clone();
    let c_cmd = cfg_sig.clone();
    let pid_login = prof.id.clone();
    let c_login = cfg_sig.clone();

    NodeBlueprint::element(
        Tag::Div,
        vec!["flex-1 min-h-0 p-5 flex flex-col gap-3 overflow-y-auto".to_string()],
        vec![],
        vec![
            checkbox_row(
                pal,
                "Run command as a login shell (-l)",
                prof.login_shell,
                Rc::new(move || {
                    mutate_profile(&c_login, &pid_login, |p| p.login_shell = !p.login_shell);
                }),
            ),
            NodeBlueprint::element(
                Tag::Div,
                vec!["flex flex-col gap-1.5 pt-1".to_string()],
                vec![],
                vec![
                    NodeBlueprint::element(
                        Tag::Span,
                        vec!["text-[12px] font-medium".to_string()],
                        vec![Attribute::property("style", format!("color: {};", pal.muted))],
                        vec![NodeBlueprint::text(
                            "Run a custom command instead of default shell (leave empty for $SHELL):",
                        )],
                    ),
                    NodeBlueprint::element(
                        Tag::Input,
                        vec!["h-[30px] px-2.5 rounded-md border font-mono text-[12px] outline-none".to_string()],
                        vec![
                            Attribute::property(
                                "placeholder",
                                "e.g. /bin/bash -i or /usr/bin/zsh",
                            ),
                            Attribute::property(
                                "value",
                                prof.custom_command.clone().unwrap_or_default(),
                            ),
                            Attribute::property(
                                "style",
                                format!(
                                    "background-color: {}; border-color: {}; color: {};",
                                    pal.surface, pal.border_strong, pal.fg
                                ),
                            ),
                            Attribute::event_listener(EventType::Input, move |e: Event| {
                                let next = e.value.trim().to_string();
                                mutate_profile(&c_cmd, &pid_cmd, |p| {
                                    p.custom_command = if next.is_empty() { None } else { Some(next) };
                                });
                            }),
                        ],
                        vec![],
                    ),
                ],
            ),
            NodeBlueprint::element(
                Tag::Span,
                vec!["text-[11.5px]".to_string()],
                vec![Attribute::property("style", format!("color: {};", pal.muted))],
                vec![NodeBlueprint::text(
                    "Command changes apply to newly opened tabs and windows using this profile.",
                )],
            ),
        ],
    )
}
