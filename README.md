# strata-terminal

Reusable VT100 / xterm-256color / 24-bit TrueColor terminal emulator, POSIX PTY backend, and drop-in interactive Strata UI `<TerminalWidget>` component.

## Features

- **Headless core (`--no-default-features`)**: Pure Rust VT100/xterm-256color/TrueColor screen grid (`TerminalEmulator`), alternate screen buffers (`vim`, `less`, `htop`), 3,000-line scrollback ring buffer, OSC title tracking, DSR/DA replies, bracketed paste, DOM-to-PTY key encoding (`dom_key_to_pty_bytes`), shell profile discovery (`TerminalProfile`), and real POSIX PTY sessions (`PtyTerminal`) using only `libc` on Unix.
- **Interactive Strata UI widget (`widget`, enabled by default)**: Drop-in `<TerminalWidget>` component, `TerminalHandle`, `TerminalOptions`, `TerminalTheme` (`--strata-terminal-*` CSS custom properties + customizable ANSI 16-color palette), `use_terminal` hook, automatic `ResizeObserver`-driven grid sizing (`TIOCSWINSZ`), wheel & keyboard scrollback, IME text commits, and semantic `data-terminal-pane` attributes.

## Quick Start

```rust,ignore
use strata::prelude::*;
use strata_terminal::prelude::*;

fn app() -> View {
    let term = use_terminal(TerminalProfile::default_profile(), ".");
    rsx! {
        <div class="w-full h-full flex flex-col">
            <TerminalWidget handle={term} />
        </div>
    }
}
```
