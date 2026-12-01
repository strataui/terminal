//! Terminal color model (`TermColor`) and CSS-token-customizable [`TerminalTheme`]
//! with 8 built-in presets (`strata_obsidian`, `strata_daylight`, `ubuntu_aubergine`,
//! `dracula`, `nord`, `solarized_dark`, `solarized_light`, `gruvbox_dark`).

/// Default ANSI 16-color palette (Strata Obsidian Dark baseline).
pub const DEFAULT_DARK_ANSI16: [&str; 16] = [
    "#0f141e", // 0 Black
    "#f87171", // 1 Red
    "#34d399", // 2 Green
    "#fbbf24", // 3 Yellow
    "#60a5fa", // 4 Blue
    "#c084fc", // 5 Magenta
    "#22d3ee", // 6 Cyan
    "#e2e8f0", // 7 White
    "#475569", // 8 Bright Black
    "#fca5a5", // 9 Bright Red
    "#6ee7b7", // 10 Bright Green
    "#fde68a", // 11 Bright Yellow
    "#93c5fd", // 12 Bright Blue
    "#d8b4fe", // 13 Bright Magenta
    "#67e8f9", // 14 Bright Cyan
    "#f8fafc", // 15 Bright White
];

/// Light-surface ANSI 16-color palette with crisp contrast on daylight themes.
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

/// Names of all 8 built-in [`TerminalTheme`] presets.
pub const BUILTIN_THEME_PRESETS: [&str; 8] = [
    "strata_obsidian",
    "strata_daylight",
    "ubuntu_aubergine",
    "dracula",
    "nord",
    "solarized_dark",
    "solarized_light",
    "gruvbox_dark",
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
/// - `--strata-terminal-selection-bg`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerminalTheme {
    pub background: String,
    pub foreground: String,
    pub cursor: String,
    pub border: String,
    pub badge_background: String,
    pub muted: String,
    pub selection_background: String,
    pub bold_is_bright: bool,
    pub ansi16: [String; 16],
}

impl Default for TerminalTheme {
    fn default() -> Self {
        Self::dark()
    }
}

impl TerminalTheme {
    /// Default dark terminal theme using `--strata-terminal-*` CSS tokens with Strata Obsidian fallbacks.
    pub fn dark() -> Self {
        Self {
            background: "var(--strata-terminal-bg, #0b0e14)".to_string(),
            foreground: "var(--strata-terminal-fg, #e2e8f0)".to_string(),
            cursor: "var(--strata-terminal-cursor, #38bdf8)".to_string(),
            border: "var(--strata-terminal-border, #1e293b)".to_string(),
            badge_background: "var(--strata-terminal-badge-bg, #182032)".to_string(),
            muted: "var(--strata-terminal-muted, #94a3b8)".to_string(),
            selection_background: "var(--strata-terminal-selection-bg, rgba(56, 189, 248, 0.28))"
                .to_string(),
            bold_is_bright: true,
            ansi16: DEFAULT_DARK_ANSI16.map(str::to_string),
        }
    }

    /// Light terminal theme using `--strata-terminal-*` CSS tokens with crisp daylight fallbacks.
    pub fn light() -> Self {
        Self {
            background: "var(--strata-terminal-bg, #f8fafc)".to_string(),
            foreground: "var(--strata-terminal-fg, #0f172a)".to_string(),
            cursor: "var(--strata-terminal-cursor, #0284c7)".to_string(),
            border: "var(--strata-terminal-border, #cbd5e1)".to_string(),
            badge_background: "var(--strata-terminal-badge-bg, #e2e8f0)".to_string(),
            muted: "var(--strata-terminal-muted, #64748b)".to_string(),
            selection_background: "var(--strata-terminal-selection-bg, rgba(2, 132, 199, 0.22))"
                .to_string(),
            bold_is_bright: false,
            ansi16: DEFAULT_LIGHT_ANSI16.map(str::to_string),
        }
    }

    /// Strata Obsidian Dark preset (direct concrete colors for immediate live preview).
    pub fn strata_obsidian() -> Self {
        Self {
            background: "#0b0e14".to_string(),
            foreground: "#e2e8f0".to_string(),
            cursor: "#38bdf8".to_string(),
            border: "#1e293b".to_string(),
            badge_background: "#182032".to_string(),
            muted: "#94a3b8".to_string(),
            selection_background: "rgba(56, 189, 248, 0.30)".to_string(),
            bold_is_bright: true,
            ansi16: DEFAULT_DARK_ANSI16.map(str::to_string),
        }
    }

    /// Strata Daylight light preset.
    pub fn strata_daylight() -> Self {
        Self {
            background: "#f8fafc".to_string(),
            foreground: "#0f172a".to_string(),
            cursor: "#0284c7".to_string(),
            border: "#cbd5e1".to_string(),
            badge_background: "#e2e8f0".to_string(),
            muted: "#64748b".to_string(),
            selection_background: "rgba(2, 132, 199, 0.24)".to_string(),
            bold_is_bright: false,
            ansi16: DEFAULT_LIGHT_ANSI16.map(str::to_string),
        }
    }

    /// Classic Ubuntu Aubergine dark terminal preset.
    pub fn ubuntu_aubergine() -> Self {
        Self {
            background: "#300a24".to_string(),
            foreground: "#ffffff".to_string(),
            cursor: "#ffffff".to_string(),
            border: "#4d1b3d".to_string(),
            badge_background: "#461838".to_string(),
            muted: "#c9a8be".to_string(),
            selection_background: "rgba(233, 84, 32, 0.38)".to_string(),
            bold_is_bright: true,
            ansi16: [
                "#2e3436", "#cc0000", "#4e9a06", "#c4a000", "#3465a4", "#75507b", "#06989a",
                "#d3d7cf", "#555753", "#ef2929", "#8ae234", "#fce94f", "#729fcf", "#ad7fa8",
                "#34e2e2", "#eeeeec",
            ]
            .map(str::to_string),
        }
    }

    /// Dracula dark terminal preset.
    pub fn dracula() -> Self {
        Self {
            background: "#282a36".to_string(),
            foreground: "#f8f8f2".to_string(),
            cursor: "#f8f8f2".to_string(),
            border: "#44475a".to_string(),
            badge_background: "#383a59".to_string(),
            muted: "#6272a4".to_string(),
            selection_background: "rgba(68, 71, 90, 0.85)".to_string(),
            bold_is_bright: true,
            ansi16: [
                "#21222c", "#ff5555", "#50fa7b", "#f1fa8c", "#bd93f9", "#ff79c6", "#8be9fd",
                "#f8f8f2", "#6272a4", "#ff6e6e", "#69ff94", "#ffffa5", "#d6acff", "#ff92df",
                "#a4ffff", "#ffffff",
            ]
            .map(str::to_string),
        }
    }

    /// Nord arctic dark preset.
    pub fn nord() -> Self {
        Self {
            background: "#2e3440".to_string(),
            foreground: "#d8dee9".to_string(),
            cursor: "#88c0d0".to_string(),
            border: "#434c5e".to_string(),
            badge_background: "#3b4252".to_string(),
            muted: "#81a1c1".to_string(),
            selection_background: "rgba(76, 86, 106, 0.75)".to_string(),
            bold_is_bright: true,
            ansi16: [
                "#3b4252", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead", "#88c0d0",
                "#e5e9f0", "#4c566a", "#bf616a", "#a3be8c", "#ebcb8b", "#81a1c1", "#b48ead",
                "#8fbcbb", "#eceff4",
            ]
            .map(str::to_string),
        }
    }

    /// Solarized Dark preset.
    pub fn solarized_dark() -> Self {
        Self {
            background: "#002b36".to_string(),
            foreground: "#839496".to_string(),
            cursor: "#93a1a1".to_string(),
            border: "#073642".to_string(),
            badge_background: "#073642".to_string(),
            muted: "#586e75".to_string(),
            selection_background: "rgba(38, 139, 210, 0.35)".to_string(),
            bold_is_bright: false,
            ansi16: [
                "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198",
                "#eee8d5", "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4",
                "#93a1a1", "#fdf6e3",
            ]
            .map(str::to_string),
        }
    }

    /// Solarized Light preset.
    pub fn solarized_light() -> Self {
        Self {
            background: "#fdf6e3".to_string(),
            foreground: "#657b83".to_string(),
            cursor: "#586e75".to_string(),
            border: "#eee8d5".to_string(),
            badge_background: "#eee8d5".to_string(),
            muted: "#93a1a1".to_string(),
            selection_background: "rgba(38, 139, 210, 0.25)".to_string(),
            bold_is_bright: false,
            ansi16: [
                "#073642", "#dc322f", "#859900", "#b58900", "#268bd2", "#d33682", "#2aa198",
                "#eee8d5", "#002b36", "#cb4b16", "#586e75", "#657b83", "#839496", "#6c71c4",
                "#93a1a1", "#fdf6e3",
            ]
            .map(str::to_string),
        }
    }

    /// Gruvbox Dark preset.
    pub fn gruvbox_dark() -> Self {
        Self {
            background: "#282828".to_string(),
            foreground: "#ebdbb2".to_string(),
            cursor: "#fabd2f".to_string(),
            border: "#3c3836".to_string(),
            badge_background: "#3c3836".to_string(),
            muted: "#a89984".to_string(),
            selection_background: "rgba(215, 153, 33, 0.32)".to_string(),
            bold_is_bright: true,
            ansi16: [
                "#282828", "#cc241d", "#98971a", "#d79921", "#458588", "#b16286", "#689d6a",
                "#a89984", "#928374", "#fb4934", "#b8bb26", "#fabd2f", "#83a598", "#d3869b",
                "#8ec07c", "#ebdbb2",
            ]
            .map(str::to_string),
        }
    }

    /// Resolves any of the 8 built-in theme preset IDs (case-insensitive) into a [`TerminalTheme`].
    pub fn from_preset(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "strata_obsidian" | "obsidian" | "dark" => Some(Self::strata_obsidian()),
            "strata_daylight" | "daylight" | "light" => Some(Self::strata_daylight()),
            "ubuntu_aubergine" | "ubuntu" | "aubergine" => Some(Self::ubuntu_aubergine()),
            "dracula" => Some(Self::dracula()),
            "nord" => Some(Self::nord()),
            "solarized_dark" | "solarized-dark" => Some(Self::solarized_dark()),
            "solarized_light" | "solarized-light" => Some(Self::solarized_light()),
            "gruvbox_dark" | "gruvbox" | "gruvbox-dark" => Some(Self::gruvbox_dark()),
            _ => None,
        }
    }

    /// Human-readable label for a preset identifier.
    pub fn preset_label(name: &str) -> &'static str {
        match name.trim().to_ascii_lowercase().as_str() {
            "strata_obsidian" | "obsidian" | "dark" => "Strata Obsidian",
            "strata_daylight" | "daylight" | "light" => "Strata Daylight",
            "ubuntu_aubergine" | "ubuntu" | "aubergine" => "Ubuntu Aubergine",
            "dracula" => "Dracula",
            "nord" => "Nord",
            "solarized_dark" | "solarized-dark" => "Solarized Dark",
            "solarized_light" | "solarized-light" => "Solarized Light",
            "gruvbox_dark" | "gruvbox" | "gruvbox-dark" => "Gruvbox Dark",
            _ => "Custom",
        }
    }

    /// Parses `#rrggbb` (including inside `var(..., #rrggbb)`) into `(r, g, b)` for OSC 10/11 replies.
    pub fn parse_css_hex_rgb(css: &str) -> Option<(u8, u8, u8)> {
        let pos = css.rfind('#')?;
        let hex = css[pos + 1..].trim_end_matches(|c: char| !c.is_ascii_hexdigit());
        if hex.len() >= 6 {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some((r, g, b))
        } else {
            None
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
                if bright_bold && theme.bold_is_bright && idx < 8 {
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
