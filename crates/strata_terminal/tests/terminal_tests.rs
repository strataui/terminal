//! Unit, PTY, and headless AppRuntime widget tests for `strata-terminal`.

use strata_terminal::{
    dom_key_to_pty_bytes, PtyTerminal, TermColor, TerminalEmulator, TerminalProfile, TerminalTheme,
};

#[test]
fn test_dom_key_to_pty_bytes_printable_and_vt100_sequences() {
    assert_eq!(
        dom_key_to_pty_bytes("a", false, false, false, false),
        Some(b"a".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes(" ", false, false, false, false),
        Some(b" ".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("Space", false, false, false, false),
        Some(b" ".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("$", false, false, true, false),
        Some(b"$".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("λ", false, false, false, false),
        Some("λ".as_bytes().to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("Enter", false, false, false, false),
        Some(vec![b'\r'])
    );
    assert_eq!(
        dom_key_to_pty_bytes("c", true, false, false, false),
        Some(vec![0x03])
    );
    assert_eq!(
        dom_key_to_pty_bytes("l", true, false, false, false),
        Some(vec![0x0c])
    );
    assert_eq!(
        dom_key_to_pty_bytes("b", false, true, false, false),
        Some(b"\x1bb".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("ArrowUp", false, false, false, false),
        Some(b"\x1b[A".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("ArrowUp", false, false, false, true),
        Some(b"\x1bOA".to_vec())
    );
    assert_eq!(
        dom_key_to_pty_bytes("Shift", false, false, true, false),
        None
    );
    assert_eq!(
        dom_key_to_pty_bytes("Control", true, false, false, false),
        None
    );
}

#[test]
fn test_vt100_ansi_sgr_colors_osc_title_and_alt_screen() {
    let mut emu = TerminalEmulator::new(40, 10);
    let _ = emu.process_bytes(
        b"\x1b]0;usr@strata: ~/workspace\x07\x1b[1;32mOK\x1b[0m \x1b[38;2;255;128;64mRGB\x1b[0m",
    );
    assert_eq!(emu.title(), Some("usr@strata: ~/workspace"));
    let snap = emu.snapshot(true);
    assert_eq!(snap.lines[0][0].text, "OK");
    assert!(snap.lines[0][0].style.bold);
    assert_eq!(snap.lines[0][0].style.fg, TermColor::Indexed(2));
    assert_eq!(snap.lines[0][2].text, "RGB");
    assert_eq!(snap.lines[0][2].style.fg, TermColor::Rgb(255, 128, 64));

    // Verify theme resolution respects custom light/dark ANSI palettes
    let light = TerminalTheme::light();
    assert_eq!(
        TermColor::Indexed(2).to_css_with_theme(&light, false),
        Some("#15803d".to_string())
    );

    // Alternate screen switch preserves main screen
    let _ = emu.process_bytes(b"\x1b[?1049hALT_CONTENT");
    assert!(emu.visible_plain_text().contains("ALT_CONTENT"));
    let _ = emu.process_bytes(b"\x1b[?1049l");
    assert!(emu.visible_plain_text().contains("OK RGB"));
    assert!(!emu.visible_plain_text().contains("ALT_CONTENT"));
}

#[cfg(unix)]
#[test]
fn test_real_bash_pty_persistent_cd_env_and_color_output() {
    let profile = TerminalProfile::default_profile();
    let pty = PtyTerminal::spawn(&profile, "/tmp", 80, 16).expect("spawn real shell PTY");
    std::thread::sleep(std::time::Duration::from_millis(120));

    pty.write_bytes(b"export STRATA_PTY_VAR=hello_terminal\r");
    pty.write_bytes(b"cd /tmp && pwd && echo $STRATA_PTY_VAR\r");

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut found = false;
    while std::time::Instant::now() < deadline {
        let txt = pty.visible_plain_text();
        if txt.contains("hello_terminal") && txt.contains("/tmp") {
            found = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    assert!(
        found,
        "Expected persistent shell env & cwd output, got:\n{}",
        pty.visible_plain_text()
    );
}

#[cfg(feature = "widget")]
#[test]
fn test_terminal_widget_renders_snapshot_auto_resizes_and_handles_keys() {
    use strata::prelude::*;
    use strata::runtime::AppRuntime;
    use strata_platform::{KeyCode, Modifiers, MouseButton, PlatformEvent};
    use strata_terminal::prelude::*;

    let handle = TerminalHandle::new_headless(40, 8, true);
    let _ = handle.feed_output(b"\x1b[32mREADY>\x1b[0m ");

    let opts = TerminalOptions {
        pane_id: "term-main".to_string(),
        ..Default::default()
    };

    let build = {
        let h = handle.clone();
        let o = opts.clone();
        move || -> View {
            rsx! {
                <div class="w-[640px] h-[240px] flex flex-col">
                    <TerminalWidget handle={h.clone()} options={o.clone()} />
                </div>
            }
        }
    };

    let mut rt = AppRuntime::new(build(), 640.0, 240.0, 1.0);
    rt.tick_frame();

    // Auto-resize via ResizeObserver should size grid cleanly for 640x240px (> 40x8).
    let snap_after_layout = handle.snapshot().expect("snapshot");
    assert!(
        snap_after_layout.cols >= 60 && snap_after_layout.rows >= 10,
        "expected auto-resize to grow grid for 640x240px, got {}x{}",
        snap_after_layout.cols,
        snap_after_layout.rows
    );

    // Inspect pane metadata via MCP to verify `data-terminal-pane` is discoverable.
    let details = rt.mcp_inspect_element_details(50.0, 50.0);
    assert_eq!(
        details.data.get("data-terminal-pane").map(String::as_str),
        Some("term-main")
    );

    // Click to focus and type `ls` into the headless local-echo PTY.
    rt.step_event(&PlatformEvent::MouseDown {
        button: MouseButton::Left,
        x: 50.0,
        y: 50.0,
    });
    rt.step_event(&PlatformEvent::MouseUp {
        button: MouseButton::Left,
        x: 50.0,
        y: 50.0,
    });
    rt.step_event(&PlatformEvent::KeyDown {
        key: KeyCode::KeyL,
        modifiers: Modifiers::default(),
    });
    rt.step_event(&PlatformEvent::KeyDown {
        key: KeyCode::KeyS,
        modifiers: Modifiers::default(),
    });
    assert!(
        handle.visible_plain_text().contains("READY> ls"),
        "expected typed characters to reach PTY, got:\n{}",
        handle.visible_plain_text()
    );
}

#[test]
fn test_utf8_osc_0_1_2_7_8_10_11_and_csi_title_stack() {
    let mut emu = TerminalEmulator::new(60, 12);
    emu.set_osc_colors((0xe2, 0xe8, 0xf0), (0x0b, 0x0e, 0x14));

    // UTF-8 title via OSC 0 terminated by BEL
    let _ = emu.process_bytes("\x1b]0;usr@host: ~/café — zsh\x07".as_bytes());
    assert_eq!(emu.title(), Some("usr@host: ~/café — zsh"));
    assert_eq!(emu.icon_name(), Some("usr@host: ~/café — zsh"));

    // Push title & icon onto stack (CSI 22;0t), override with OSC 2 (ST terminated) & OSC 1
    let _ = emu.process_bytes(b"\x1b[22;0t");
    let _ = emu.process_bytes("\x1b]2;vim — main.rs\x1b\\\x1b]1;vim\x07".as_bytes());
    assert_eq!(emu.title(), Some("vim — main.rs"));
    assert_eq!(emu.icon_name(), Some("vim"));

    // Pop title & icon from stack (CSI 23;0t)
    let _ = emu.process_bytes(b"\x1b[23;0t");
    assert_eq!(emu.title(), Some("usr@host: ~/café — zsh"));
    assert_eq!(emu.icon_name(), Some("usr@host: ~/café — zsh"));

    // OSC 7 percent-encoded file URI CWD
    let _ = emu.process_bytes(b"\x1b]7;file://workstation/home/usr/My%20Projects/strata%20ui\x07");
    assert_eq!(emu.cwd(), Some("/home/usr/My Projects/strata ui"));

    // OSC 8 hyperlinks persist across SGR 0 until explicitly closed
    let _ = emu.process_bytes(
        b"\x1b]8;;https://strataui.dev\x1b\\\x1b[32mStrata\x1b[0m Docs\x1b]8;;\x1b\\ plain",
    );
    let snap = emu.snapshot(true);
    let linked: Vec<_> = snap.lines[0]
        .iter()
        .filter(|r| r.hyperlink.as_deref() == Some("https://strataui.dev"))
        .map(|r| r.text.as_str())
        .collect();
    assert_eq!(linked.join(""), "Strata Docs");
    assert!(snap.lines[0]
        .iter()
        .any(|r| r.text.contains("plain") && r.hyperlink.is_none()));

    // OSC 10;? and OSC 11;? query replies
    let replies = emu.process_bytes(b"\x1b]10;?\x07\x1b]11;?\x1b\\");
    let reply_str = String::from_utf8_lossy(&replies);
    assert!(
        reply_str.contains("\x1b]10;rgb:e2e2/e8e8/f0f0\x07"),
        "unexpected OSC 10 reply: {reply_str:?}"
    );
    assert!(
        reply_str.contains("\x1b]11;rgb:0b0b/0e0e/1414\x07"),
        "unexpected OSC 11 reply: {reply_str:?}"
    );

    // BEL counter increments strictly on 0x07 in Ground state (not OSC BEL terminators)
    let before_bell = emu.bell_count();
    let _ = emu.process_bytes(b"\x07\x07");
    assert_eq!(emu.bell_count(), before_bell + 2);
}

#[test]
fn test_soft_reset_hard_reset_dynamic_scrollback_search_and_selection() {
    use strata_terminal::{TerminalGridPos, TerminalSearchOptions, TerminalSelection};

    let mut emu = TerminalEmulator::with_scrollback(40, 6, 50);
    for i in 0..12 {
        let line = format!("line-{i:02} alpha_token BETA beta\r\n");
        let _ = emu.process_bytes(line.as_bytes());
    }

    // Search across scrollback + screen (case-insensitive vs case-sensitive vs whole-word)
    let ci = emu.search_text("beta", TerminalSearchOptions::default());
    assert_eq!(ci.len(), 24, "expected 2 matches per line across 12 lines");
    let cs = emu.search_text(
        "BETA",
        TerminalSearchOptions {
            case_sensitive: true,
            match_whole_word: true,
        },
    );
    assert_eq!(cs.len(), 12);
    let partial_blocked = emu.search_text(
        "alpha",
        TerminalSearchOptions {
            case_sensitive: false,
            match_whole_word: true,
        },
    );
    assert!(
        partial_blocked.is_empty(),
        "whole-word search should not match prefix inside alpha_token"
    );

    // Word bounds + selection extraction on first scrollback line (`line-00 alpha_token BETA beta`)
    let (w0, w1) = emu.word_bounds_at(0, 10);
    let sel_word = emu.extract_selection_text(TerminalSelection::new(
        TerminalGridPos::new(0, w0),
        TerminalGridPos::new(0, w1),
    ));
    assert_eq!(sel_word, "alpha_token");

    // Dynamic scrollback cap trims oldest lines cleanly
    emu.set_max_scrollback(3);
    assert!(emu.snapshot(true).max_scroll <= 3);

    // Soft reset (CSI ! p) resets cursor visibility / app cursor keys without wiping text
    let _ = emu.process_bytes(b"\x1b[?25l\x1b[?1h\x1b[!p");
    assert!(!emu.app_cursor_keys());
    assert!(emu.snapshot(true).cursor_visible);
    assert!(emu.visible_plain_text().contains("line-11"));

    // Hard reset (ESC c) clears scrollback & screen
    let _ = emu.process_bytes(b"\x1bc");
    assert_eq!(emu.snapshot(true).max_scroll, 0);
    assert!(emu.visible_plain_text().trim().is_empty());
}

#[test]
fn test_pty_read_only_guard_and_builtin_theme_presets() {
    use strata_terminal::BUILTIN_THEME_PRESETS;

    let pty = PtyTerminal::new_headless(40, 8, true);
    pty.write_bytes(b"ok");
    assert!(pty.visible_plain_text().contains("ok"));

    pty.set_read_only(true);
    pty.write_bytes(b"blocked");
    pty.paste_text("pasted");
    let text = pty.visible_plain_text();
    assert!(!text.contains("blocked"));
    assert!(!text.contains("pasted"));

    pty.set_read_only(false);
    pty.write_bytes(b"_yes");
    assert!(pty.visible_plain_text().contains("ok_yes"));

    assert_eq!(BUILTIN_THEME_PRESETS.len(), 8);
    for preset in BUILTIN_THEME_PRESETS {
        let theme = TerminalTheme::from_preset(preset)
            .unwrap_or_else(|| panic!("preset {preset} must resolve"));
        assert!(TerminalTheme::parse_css_hex_rgb(&theme.background).is_some());
        assert!(TerminalTheme::parse_css_hex_rgb(&theme.foreground).is_some());
        assert!(!TerminalTheme::preset_label(preset).is_empty());
    }
}

#[cfg(feature = "widget")]
#[test]
fn test_terminal_widget_osc_title_callback_show_header_and_readonly() {
    use std::cell::RefCell;
    use std::rc::Rc;
    use strata::prelude::*;
    use strata::runtime::AppRuntime;
    use strata_platform::{KeyCode, Modifiers, MouseButton, PlatformEvent};
    use strata_terminal::prelude::*;

    let handle = TerminalHandle::new_headless(60, 10, true);
    let _ = handle.feed_output(b"\x1b]2;usr@dev: ~/strata\x07hello_world beta\r\n");

    let seen_titles: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
    let titles_cb = seen_titles.clone();

    let opts = TerminalOptions {
        pane_id: "term-hdr".to_string(),
        show_header: true,
        read_only: true,
        on_title_change: Some(Rc::new(move |t| titles_cb.borrow_mut().push(t))),
        ..Default::default()
    };

    let build = {
        let h = handle.clone();
        let o = opts.clone();
        move || -> View {
            rsx! {
                <div class="w-[640px] h-[240px] flex flex-col">
                    <TerminalWidget handle={h.clone()} options={o.clone()} />
                </div>
            }
        }
    };

    let mut rt = AppRuntime::new(build(), 640.0, 240.0, 1.0);
    rt.tick_frame();

    assert_eq!(
        seen_titles.borrow().as_slice(),
        &["usr@dev: ~/strata".to_string()],
        "on_title_change must fire when OSC title updates"
    );

    // Click and attempt to type while read_only == true -> must be ignored.
    rt.step_event(&PlatformEvent::MouseDown {
        button: MouseButton::Left,
        x: 40.0,
        y: 60.0,
    });
    rt.step_event(&PlatformEvent::MouseUp {
        button: MouseButton::Left,
        x: 40.0,
        y: 60.0,
    });
    rt.step_event(&PlatformEvent::KeyDown {
        key: KeyCode::KeyX,
        modifiers: Modifiers::default(),
    });
    assert!(
        !handle.visible_plain_text().contains('x'),
        "read-only terminal must block typed keystrokes"
    );
}

#[cfg(feature = "widget")]
#[test]
fn test_terminal_widget_double_click_word_selection_and_copy() {
    use std::cell::RefCell;
    use std::rc::Rc;
    use strata::prelude::*;
    use strata::runtime::AppRuntime;
    use strata_platform::{KeyCode, Modifiers, MouseButton, PlatformEvent};
    use strata_terminal::prelude::*;

    let handle = TerminalHandle::new_headless(60, 10, false);
    let _ = handle.feed_output(b"alpha_token second_word\r\n");

    let copied: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let copied_cb = copied.clone();

    let opts = TerminalOptions {
        pane_id: "term-sel".to_string(),
        on_copy: Some(Rc::new(move |s| *copied_cb.borrow_mut() = Some(s))),
        ..Default::default()
    };

    let build = {
        let h = handle.clone();
        let o = opts.clone();
        move || -> View {
            rsx! {
                <div class="w-[640px] h-[240px] flex flex-col">
                    <TerminalWidget handle={h.clone()} options={o.clone()} />
                </div>
            }
        }
    };

    let mut rt = AppRuntime::new(build(), 640.0, 240.0, 1.0);
    rt.tick_frame();

    // Double-click over `alpha_token` (left_pad = 12px, top_pad = 6px -> x=30, y=14 hits row 0 col ~2)
    for _ in 0..2 {
        rt.step_event(&PlatformEvent::MouseDown {
            button: MouseButton::Left,
            x: 30.0,
            y: 14.0,
        });
        rt.step_event(&PlatformEvent::MouseUp {
            button: MouseButton::Left,
            x: 30.0,
            y: 14.0,
        });
    }
    assert_eq!(handle.selected_text().as_deref(), Some("alpha_token"));

    // Ctrl+Shift+C copies the selected word rather than full screen text
    rt.step_event(&PlatformEvent::KeyDown {
        key: KeyCode::KeyC,
        modifiers: Modifiers {
            ctrl: true,
            shift: true,
            alt: false,
            meta: false,
        },
    });
    assert_eq!(copied.borrow().as_deref(), Some("alpha_token"));

    // Verify search results highlight cleanly without panic
    let matches = handle.search_text("second", TerminalSearchOptions::default());
    assert_eq!(matches.len(), 1);
    handle.set_search_results(matches, Some(0));
    rt.tick_frame();
}


