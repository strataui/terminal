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
