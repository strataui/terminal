//! DOM `KeyDown` to standard xterm / VT100 PTY byte sequence encoder.

/// Translates a DOM `KeyDown` event into standard xterm / VT100 PTY byte sequences.
///
/// Handles control chords (`Ctrl+C`, `Ctrl+L`, `Ctrl+D`, etc.), `Alt+<char>` readline meta keys,
/// navigation/function keys (`Enter`, `Backspace`, `Tab`, `Shift+Tab`, arrows, `Home`/`End`,
/// `PageUp`/`PageDown`, `F1`–`F12`), and plain printable characters (single-codepoint UTF-8).
/// Strata automatically deduplicates any follow-up OS `ReceivedCharacter` event after a handled
/// `KeyDown`, while multi-character IME commits continue to flow through `EventType::Input`.
pub fn dom_key_to_pty_bytes(
    key: &str,
    ctrl: bool,
    alt: bool,
    shift: bool,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    // Ctrl+<letter> or Ctrl+punctuation control codes (0x01..0x1f)
    if ctrl && !alt {
        let low = key.to_ascii_lowercase();
        if low.len() == 1 {
            let b = low.as_bytes()[0];
            if b.is_ascii_lowercase() {
                return Some(vec![b - b'a' + 1]);
            }
            match b {
                b'[' | b'3' => return Some(vec![0x1b]),
                b'\\' | b'4' => return Some(vec![0x1c]),
                b']' | b'5' => return Some(vec![0x1d]),
                b'^' | b'6' => return Some(vec![0x1e]),
                b'_' | b'-' | b'7' => return Some(vec![0x1f]),
                b' ' | b'2' | b'@' => return Some(vec![0x00]),
                _ => {}
            }
        }
        match key {
            "BracketLeft" => return Some(vec![0x1b]),
            "Backslash" => return Some(vec![0x1c]),
            "BracketRight" => return Some(vec![0x1d]),
            "Space" => return Some(vec![0x00]),
            "ArrowUp" => return Some(b"\x1b[1;5A".to_vec()),
            "ArrowDown" => return Some(b"\x1b[1;5B".to_vec()),
            "ArrowRight" => return Some(b"\x1b[1;5C".to_vec()),
            "ArrowLeft" => return Some(b"\x1b[1;5D".to_vec()),
            "Home" => return Some(b"\x1b[1;5H".to_vec()),
            "End" => return Some(b"\x1b[1;5F".to_vec()),
            "Backspace" => return Some(vec![0x17]), // Ctrl+W word erase
            "Delete" => return Some(b"\x1b[3;5~".to_vec()),
            _ => {}
        }
    }

    // Alt+<char> (bash readline meta keys: Alt+B, Alt+F, Alt+D, Alt+.)
    if alt && !ctrl && key.chars().count() == 1 {
        let mut out = vec![0x1b];
        out.extend_from_slice(key.as_bytes());
        return Some(out);
    }

    match key {
        "Enter" | "Return" => Some(vec![b'\r']),
        "Backspace" => Some(vec![0x7f]),
        "Tab" => Some(if shift {
            b"\x1b[Z".to_vec()
        } else {
            vec![b'\t']
        }),
        "Escape" => Some(vec![0x1b]),
        "Space" if !ctrl && !alt => Some(vec![b' ']),
        "ArrowUp" => Some(if alt {
            b"\x1b[1;3A".to_vec()
        } else if app_cursor {
            b"\x1bOA".to_vec()
        } else {
            b"\x1b[A".to_vec()
        }),
        "ArrowDown" => Some(if alt {
            b"\x1b[1;3B".to_vec()
        } else if app_cursor {
            b"\x1bOB".to_vec()
        } else {
            b"\x1b[B".to_vec()
        }),
        "ArrowRight" => Some(if alt {
            b"\x1b[1;3C".to_vec()
        } else if app_cursor {
            b"\x1bOC".to_vec()
        } else {
            b"\x1b[C".to_vec()
        }),
        "ArrowLeft" => Some(if alt {
            b"\x1b[1;3D".to_vec()
        } else if app_cursor {
            b"\x1bOD".to_vec()
        } else {
            b"\x1b[D".to_vec()
        }),
        "Home" => Some(if app_cursor {
            b"\x1bOH".to_vec()
        } else {
            b"\x1b[H".to_vec()
        }),
        "End" => Some(if app_cursor {
            b"\x1bOF".to_vec()
        } else {
            b"\x1b[F".to_vec()
        }),
        "Insert" => Some(b"\x1b[2~".to_vec()),
        "Delete" => Some(b"\x1b[3~".to_vec()),
        "PageUp" => Some(b"\x1b[5~".to_vec()),
        "PageDown" => Some(b"\x1b[6~".to_vec()),
        "F1" => Some(b"\x1bOP".to_vec()),
        "F2" => Some(b"\x1bOQ".to_vec()),
        "F3" => Some(b"\x1bOR".to_vec()),
        "F4" => Some(b"\x1bOS".to_vec()),
        "F5" => Some(b"\x1b[15~".to_vec()),
        "F6" => Some(b"\x1b[17~".to_vec()),
        "F7" => Some(b"\x1b[18~".to_vec()),
        "F8" => Some(b"\x1b[19~".to_vec()),
        "F9" => Some(b"\x1b[20~".to_vec()),
        "F10" => Some(b"\x1b[21~".to_vec()),
        "F11" => Some(b"\x1b[23~".to_vec()),
        "F12" => Some(b"\x1b[24~".to_vec()),
        other if !ctrl && !alt && other.chars().count() == 1 => {
            if let Some(ch) = other.chars().next() {
                if !ch.is_control() && ch != '\x7f' {
                    return Some(other.as_bytes().to_vec());
                }
            }
            None
        }
        _ => None,
    }
}
