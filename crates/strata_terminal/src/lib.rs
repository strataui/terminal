//! Reusable VT100 / xterm-256color / 24-bit TrueColor terminal emulator, POSIX PTY backend,
//! and drop-in interactive Strata UI `<TerminalWidget>` component.
//!
//! # Features
//! - `widget` (enabled by default): Exports [`TerminalWidget`], [`TerminalHandle`],
//!   [`TerminalOptions`], [`TerminalCursorStyle`], [`use_terminal`], and [`render_terminal_widget`].
//! - Disable default features (`default-features = false`) for a zero-UI, headless PTY + VT100
//!   terminal engine depending only on `std` (plus `libc` on Unix).

pub mod emulator;
pub mod keymap;
pub mod profile;
pub mod pty;
pub mod theme;
#[cfg(feature = "widget")]
pub mod widget;

pub use emulator::{CellStyle, TermCell, TerminalEmulator, TerminalSnapshot, TerminalSpanRun};
pub use keymap::dom_key_to_pty_bytes;
pub use profile::TerminalProfile;
pub use pty::{PtySpawnOptions, PtyTerminal};
pub use theme::{TermColor, TerminalTheme};
#[cfg(feature = "widget")]
pub use widget::{
    render_terminal_widget, use_terminal, TerminalCursorStyle, TerminalHandle, TerminalOptions,
    TerminalWidget,
};

pub mod prelude {
    pub use crate::emulator::{
        CellStyle, TermCell, TerminalEmulator, TerminalSnapshot, TerminalSpanRun,
    };
    pub use crate::keymap::dom_key_to_pty_bytes;
    pub use crate::profile::TerminalProfile;
    pub use crate::pty::{PtySpawnOptions, PtyTerminal};
    pub use crate::theme::{TermColor, TerminalTheme};
    #[cfg(feature = "widget")]
    pub use crate::widget::{
        render_terminal_widget, use_terminal, TerminalCursorStyle, TerminalHandle, TerminalOptions,
        TerminalWidget,
    };
}
