//! Terminal color model (`TermColor`) and CSS-token-customizable [`TerminalTheme`].

/// Default ANSI 16-color palette (dark terminal baseline).
pub const DEFAULT_DARK_ANSI16: [&str; 16] = [
    "#000000", // 0 Black
    "#cd3131", // 1 Red
    "#0dbc79", // 2 Green
    "#e5e510", // 3 Yellow
    "#2472c8", // 4 Blue
    "#bc3fbc", // 5 Magenta
    "#11a8cd", // 6 Cyan
    "#e5e5e5", // 7 White
    "#666666", // 8 Bright Black
    "#f14c4c", // 9 Bright Red
    "#23d18b", // 10 Bright Green
    "#f5f543", // 11 Bright Yellow
    "#3b8eea", // 12 Bright Blue
    "#d670d6", // 13 Bright Magenta
    "#29b8db", // 14 Bright Cyan
    "#e5e5e5", // 15 Bright White
];

/// Light-surface ANSI 16-color palette with readable contrast on daylight themes.
pub const DEFAULT_LIGHT_ANSI16: [&str; 16] = [
    "#18181b", // 0 Black
    "#b91c1c", // 1 Red
    "#15803d", // 2 Green
    "#a16207", // 3 Yellow
    "#1d4ed8", // 4 Blue
    "#9333ea", // 5 Magenta
    "#0e7490", // 6 Cyan
    "#52525b", // 7 White
    "#71717a", // 8 Bright Black
    "#dc2626", // 9 Bright Red
    "#16a34a", // 10 Bright Green
    "#ca8a04", // 11 Bright Yellow
    "#2563eb", // 12 Bright Blue
    "#a855f7", // 13 Bright Magenta
    "#0891b2", // 14 Bright Cyan
    "#3f3f46", // 15 Bright White
];

/// Theme configuration for [`crate::TerminalWidget`] using CSS custom properties with fallbacks.
///
/// Downstream apps can override colors globally via CSS tokens:
/// - `--strata-terminal-bg`
/// - `--strata-terminal-fg`
/// - `--strata-terminal-cursor`
/// - `--strata-terminal-border`
/// - `--strata-terminal-badge-bg`
/// - `--strata-terminal-muted`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalTheme {
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub border: String,
    pub badge_background: String,
    pub muted: String,
    pub ansi16: [String; 16],
}

impl Default for TerminalTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl TerminalTheme {
    /// Default dark terminal theme using `--strata-terminal-*` CSS tokens with crisp dark fallbacks.
    pub fn dark() -> Self {
        Self {
            background: "var(--strata-terminal-bg, #141417)".to_string(),
            foreground: "var(--strata-terminal-fg, #e4e4e7)".to_string(),
            cursor: "var(--strata-terminal-cursor, #e4e4e7)".to_string(),
            border: "var(--strata-terminal-border, #27272a)".to_string(),
            badge_background: "var(--strata-terminal-badge-bg, #27272a)".to_string(),
            muted: "var(--strata-terminal-muted, #a1a1aa)".to_string(),
            ansi16: DEFAULT_DARK_ANSI16.map(str::to_string),
        }
    }

    /// Light terminal theme using `--strata-terminal-*` CSS tokens with crisp light fallbacks.
    pub fn light() -> Self {
        Self {
            background: "var(--strata-terminal-bg, #fafafa)".to_string(),
            foreground: "var(--strata-terminal-fg, #18181b)".to_string(),
            cursor: "var(--strata-terminal-cursor, #18181b)".to_string(),
            border: "var(--strata-terminal-border, #e4e4e7)".to_string(),
            badge_background: "var(--strata-terminal-badge-bg, #f4f4f5)".to_string(),
            muted: "var(--strata-terminal-muted, #71717a)".to_string(),
            ansi16: DEFAULT_LIGHT_ANSI16.map(str::to_string),
        }
    }

    /// Resolves an xterm-256 color index against this theme's 16-color ANSI palette and the
    /// standard 6x6x6 RGB cube + 24-step grayscale ramp.
    pub fn xterm_256_css(&self, idx: u8) -> String {
        if idx < 16 {
            return self.ansi16[idx as usize].clone();
        }
        xterm_256_extended_hex(idx)
    }
}

/// Terminal foreground / background color representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermColor {
    DefaultFg,
    DefaultBg,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl TermColor {
    /// Converts a foreground color into CSS using the default dark ANSI palette.
    pub fn to_css(self, default_fg: &str, _default_bg: &str, bright_bold: bool) -> Option<String> {
        match self {
            Self::DefaultFg => Some(default_fg.to_string()),
            Self::DefaultBg => None,
            Self::Indexed(mut idx) => {
                if bright_bold && idx < 8 {
                    idx += 8;
                }
                Some(xterm_256_hex(idx))
            }
            Self::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        }
    }

    /// Converts a background color into CSS using the default dark ANSI palette.
    pub fn to_bg_css(self, default_fg: &str) -> Option<String> {
        match self {
            Self::DefaultBg => None,
            Self::DefaultFg => Some(default_fg.to_string()),
            Self::Indexed(idx) => Some(xterm_256_hex(idx)),
            Self::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        }
    }

    /// Converts a foreground color into CSS using a custom [`TerminalTheme`].
    pub fn to_css_with_theme(self, theme: &TerminalTheme, bright_bold: bool) -> Option<String> {
        match self {
            Self::DefaultFg => Some(theme.foreground.clone()),
            Self::DefaultBg => None,
            Self::Indexed(mut idx) => {
                if bright_bold && idx < 8 {
                    idx += 8;
                }
                Some(theme.xterm_256_css(idx))
            }
            Self::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        }
    }

    /// Converts a background color into CSS using a custom [`TerminalTheme`].
    pub fn to_bg_css_with_theme(self, theme: &TerminalTheme) -> Option<String> {
        match self {
            Self::DefaultBg => None,
            Self::DefaultFg => Some(theme.foreground.clone()),
            Self::Indexed(idx) => Some(theme.xterm_256_css(idx)),
            Self::Rgb(r, g, b) => Some(format!("#{r:02x}{g:02x}{b:02x}")),
        }
    }
}

pub fn xterm_256_hex(idx: u8) -> String {
    if idx < 16 {
        return DEFAULT_DARK_ANSI16[idx as usize].to_string();
    }
    xterm_256_extended_hex(idx)
}

fn xterm_256_extended_hex(idx: u8) -> String {
    if idx < 232 {
        let c = idx - 16;
        let r = c / 36;
        let g = (c % 36) / 6;
        let b = c % 6;
        let to_v = |n: u8| if n == 0 { 0u8 } else { 55 + n * 40 };
        return format!("#{:02x}{:02x}{:02x}", to_v(r), to_v(g), to_v(b));
    }
    let gray = 8 + (idx - 232) * 10;
    format!("#{gray:02x}{gray:02x}{gray:02x}")
}
