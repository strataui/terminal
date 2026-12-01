//! Persistent typed configuration, profiles, themes, and shortcut matching for `terminal_app`.
//!
//! Configuration is stored atomically as pretty JSON at:
//! `$XDG_CONFIG_HOME/strata-terminal/config.json` (fallback `~/.config/strata-terminal/config.json`).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use strata_platform::{KeyCode, Modifiers};
use strata_terminal::prelude::*;

/// Window chrome theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemeVariant {
    #[default]
    Dark,
    Light,
    System,
}

impl ThemeVariant {
    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark style",
            Self::Light => "Light style",
            Self::System => "System default",
        }
    }
}

/// Behavior when requesting a new terminal session from the header `+` button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OpenNewTerminalIn {
    #[default]
    Tab,
    Window,
}

impl OpenNewTerminalIn {
    pub fn label(self) -> &'static str {
        match self {
            Self::Tab => "Tab",
            Self::Window => "Window",
        }
    }
}

/// Insertion position when opening a new tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum NewTabPosition {
    #[default]
    Last,
    NextToCurrent,
}

impl NewTabPosition {
    pub fn label(self) -> &'static str {
        match self {
            Self::Last => "Last",
            Self::NextToCurrent => "Next to current",
        }
    }
}

/// Serializable cursor geometry choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CursorShapePref {
    #[default]
    Block,
    IBeam,
    Underline,
}

impl CursorShapePref {
    pub fn to_widget_style(self) -> TerminalCursorStyle {
        match self {
            Self::Block => TerminalCursorStyle::Block,
            Self::IBeam => TerminalCursorStyle::Line,
            Self::Underline => TerminalCursorStyle::Underline,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Block => "Block",
            Self::IBeam => "I-Beam",
            Self::Underline => "Underline",
        }
    }
}

/// Global desktop terminal application preferences.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalConfig {
    pub enable_mnemonics: bool,
    pub enable_menu_accelerator: bool,
    pub theme_variant: ThemeVariant,
    pub open_new_terminals_in: OpenNewTerminalIn,
    pub new_tab_position: NewTabPosition,
    pub show_scrollbar: bool,
}

impl Default for GlobalConfig {
    fn default() -> Self {
        Self {
            enable_mnemonics: false,
            enable_menu_accelerator: true,
            theme_variant: ThemeVariant::Dark,
            open_new_terminals_in: OpenNewTerminalIn::Tab,
            new_tab_position: NewTabPosition::Last,
            show_scrollbar: true,
        }
    }
}

/// Rebindable desktop terminal keyboard shortcuts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShortcutsConfig {
    pub new_tab: String,
    pub new_window: String,
    pub close_tab: String,
    pub copy: String,
    pub paste: String,
    pub find: String,
    pub zoom_in: String,
    pub zoom_out: String,
    pub zoom_reset: String,
    pub fullscreen: String,
    pub preferences: String,
    pub reset_and_clear: String,
}

impl Default for ShortcutsConfig {
    fn default() -> Self {
        Self {
            new_tab: "Ctrl+Shift+T".to_string(),
            new_window: "Ctrl+Shift+N".to_string(),
            close_tab: "Ctrl+Shift+W".to_string(),
            copy: "Ctrl+Shift+C".to_string(),
            paste: "Ctrl+Shift+V".to_string(),
            find: "Ctrl+Shift+F".to_string(),
            zoom_in: "Ctrl++".to_string(),
            zoom_out: "Ctrl+-".to_string(),
            zoom_reset: "Ctrl+0".to_string(),
            fullscreen: "F11".to_string(),
            preferences: "Ctrl+,".to_string(),
            reset_and_clear: "Ctrl+Shift+K".to_string(),
        }
    }
}

impl ShortcutsConfig {
    /// Returns all shortcut entries as `(key_id, label, current_binding)` for Preferences UI.
    pub fn entries(&self) -> Vec<(&'static str, &'static str, String)> {
        vec![
            ("new_tab", "New Tab", self.new_tab.clone()),
            ("new_window", "New Window", self.new_window.clone()),
            ("close_tab", "Close Tab", self.close_tab.clone()),
            ("copy", "Copy", self.copy.clone()),
            ("paste", "Paste", self.paste.clone()),
            ("find", "Find", self.find.clone()),
            ("zoom_in", "Zoom In", self.zoom_in.clone()),
            ("zoom_out", "Zoom Out", self.zoom_out.clone()),
            ("zoom_reset", "Normal Size", self.zoom_reset.clone()),
            ("fullscreen", "Full Screen", self.fullscreen.clone()),
            ("preferences", "Preferences", self.preferences.clone()),
            (
                "reset_and_clear",
                "Reset and Clear",
                self.reset_and_clear.clone(),
            ),
        ]
    }

    pub fn set_by_id(&mut self, id: &str, binding: String) {
        match id {
            "new_tab" => self.new_tab = binding,
            "new_window" => self.new_window = binding,
            "close_tab" => self.close_tab = binding,
            "copy" => self.copy = binding,
            "paste" => self.paste = binding,
            "find" => self.find = binding,
            "zoom_in" => self.zoom_in = binding,
            "zoom_out" => self.zoom_out = binding,
            "zoom_reset" => self.zoom_reset = binding,
            "fullscreen" => self.fullscreen = binding,
            "preferences" => self.preferences = binding,
            "reset_and_clear" => self.reset_and_clear = binding,
            _ => {}
        }
    }
}

/// Checks whether a platform `KeyDown` event matches a shortcut spec like `"Ctrl+Shift+T"` or `"F11"`.
pub fn shortcut_matches(spec: &str, key: KeyCode, mods: Modifiers) -> bool {
    let trimmed = spec.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("disabled") {
        return false;
    }

    let mut req_ctrl = false;
    let mut req_shift = false;
    let mut req_alt = false;
    let mut req_meta = false;

    // Handle trailing `+` or `-` keys such as `"Ctrl++"` or `"Ctrl+Shift++"` cleanly.
    let mut tokens: Vec<&str> = Vec::new();
    let mut rest = trimmed;
    while !rest.is_empty() {
        if rest == "+" {
            tokens.push("+");
            break;
        }
        if let Some(idx) = rest.find('+') {
            let head = &rest[..idx];
            let tail = &rest[idx + 1..];
            if !head.is_empty() {
                tokens.push(head);
            }
            if tail == "+" {
                tokens.push("+");
                break;
            }
            rest = tail;
        } else {
            tokens.push(rest);
            break;
        }
    }
    if tokens.is_empty() {
        return false;
    }
    let key_tok = tokens.pop().unwrap_or("");
    for m in tokens {
        match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => req_ctrl = true,
            "shift" => req_shift = true,
            "alt" => req_alt = true,
            "meta" | "super" | "cmd" => req_meta = true,
            _ => {}
        }
    }

    let key_ok = match key_tok.to_ascii_lowercase().as_str() {
        "+" | "=" | "equals" | "plus" => {
            if key == KeyCode::Equals && mods.ctrl == req_ctrl && mods.alt == req_alt && mods.meta == req_meta {
                // Allow Ctrl+= and Ctrl+Shift+= (Ctrl++) for Zoom In naturally.
                return true;
            }
            false
        }
        "-" | "minus" => key == KeyCode::Minus,
        "," | "comma" => key == KeyCode::Comma,
        "." | "period" => key == KeyCode::Period,
        "/" | "slash" => key == KeyCode::Slash,
        "0" => key == KeyCode::Digit0,
        "1" => key == KeyCode::Digit1,
        "2" => key == KeyCode::Digit2,
        "3" => key == KeyCode::Digit3,
        "4" => key == KeyCode::Digit4,
        "5" => key == KeyCode::Digit5,
        "6" => key == KeyCode::Digit6,
        "7" => key == KeyCode::Digit7,
        "8" => key == KeyCode::Digit8,
        "9" => key == KeyCode::Digit9,
        "a" => key == KeyCode::KeyA,
        "b" => key == KeyCode::KeyB,
        "c" => key == KeyCode::KeyC,
        "d" => key == KeyCode::KeyD,
        "e" => key == KeyCode::KeyE,
        "f" => key == KeyCode::KeyF,
        "g" => key == KeyCode::KeyG,
        "h" => key == KeyCode::KeyH,
        "i" => key == KeyCode::KeyI,
        "j" => key == KeyCode::KeyJ,
        "k" => key == KeyCode::KeyK,
        "l" => key == KeyCode::KeyL,
        "m" => key == KeyCode::KeyM,
        "n" => key == KeyCode::KeyN,
        "o" => key == KeyCode::KeyO,
        "p" => key == KeyCode::KeyP,
        "q" => key == KeyCode::KeyQ,
        "r" => key == KeyCode::KeyR,
        "s" => key == KeyCode::KeyS,
        "t" => key == KeyCode::KeyT,
        "u" => key == KeyCode::KeyU,
        "v" => key == KeyCode::KeyV,
        "w" => key == KeyCode::KeyW,
        "x" => key == KeyCode::KeyX,
        "y" => key == KeyCode::KeyY,
        "z" => key == KeyCode::KeyZ,
        "f1" => key == KeyCode::F1,
        "f2" => key == KeyCode::F2,
        "f3" => key == KeyCode::F3,
        "f4" => key == KeyCode::F4,
        "f5" => key == KeyCode::F5,
        "f6" => key == KeyCode::F6,
        "f7" => key == KeyCode::F7,
        "f8" => key == KeyCode::F8,
        "f9" => key == KeyCode::F9,
        "f10" => key == KeyCode::F10,
        "f11" => key == KeyCode::F11,
        "f12" => key == KeyCode::F12,
        "tab" => key == KeyCode::Tab,
        "enter" => key == KeyCode::Enter,
        "escape" | "esc" => key == KeyCode::Escape,
        _ => false,
    };

    key_ok
        && mods.ctrl == req_ctrl
        && mods.shift == req_shift
        && mods.alt == req_alt
        && mods.meta == req_meta
}

/// Formats a pressed platform key + modifiers into a canonical shortcut string for Preferences rebinding.
pub fn format_key_combo(key: KeyCode, mods: Modifiers) -> Option<String> {
    let key_name = match key {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::Equals => "+",
        KeyCode::Minus => "-",
        KeyCode::Comma => ",",
        KeyCode::Period => ".",
        KeyCode::Slash => "/",
        KeyCode::Tab => "Tab",
        _ => return None,
    };
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl");
    }
    if mods.shift {
        parts.push("Shift");
    }
    if mods.alt {
        parts.push("Alt");
    }
    if mods.meta {
        parts.push("Super");
    }
    parts.push(key_name);
    Some(parts.join("+"))
}

/// User-editable terminal profile (Text, Colors, Scrolling, Command).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalProfileConfig {
    pub id: String,
    pub name: String,
    pub font_family: String,
    pub font_size: f32,
    pub line_height_scale: f32,
    pub cursor_shape: CursorShapePref,
    pub cursor_blink: bool,
    pub theme_preset: String,
    pub use_custom_colors: bool,
    pub fg_hex: String,
    pub bg_hex: String,
    pub cursor_hex: String,
    pub ansi16: [String; 16],
    pub bold_is_bright: bool,
    pub scrollback_lines: usize,
    pub unlimited_scrollback: bool,
    pub scroll_on_output: bool,
    pub scroll_on_keystroke: bool,
    pub visual_bell: bool,
    pub custom_command: Option<String>,
    pub login_shell: bool,
}

impl Default for TerminalProfileConfig {
    fn default() -> Self {
        let base = TerminalTheme::strata_obsidian();
        Self {
            id: "default".to_string(),
            name: "Default".to_string(),
            font_family: "JetBrains Mono, DejaVu Sans Mono, monospace".to_string(),
            font_size: 13.5,
            line_height_scale: 1.40,
            cursor_shape: CursorShapePref::Block,
            cursor_blink: true,
            theme_preset: "strata_obsidian".to_string(),
            use_custom_colors: false,
            fg_hex: base.foreground,
            bg_hex: base.background,
            cursor_hex: base.cursor,
            ansi16: base.ansi16,
            bold_is_bright: true,
            scrollback_lines: 3000,
            unlimited_scrollback: false,
            scroll_on_output: false,
            scroll_on_keystroke: true,
            visual_bell: true,
            custom_command: None,
            login_shell: false,
        }
    }
}

impl TerminalProfileConfig {
    /// Applies a named built-in theme preset onto this profile's color fields.
    pub fn apply_preset(&mut self, preset: &str) {
        if let Some(theme) = TerminalTheme::from_preset(preset) {
            self.theme_preset = preset.to_string();
            self.use_custom_colors = false;
            self.fg_hex = theme.foreground;
            self.bg_hex = theme.background;
            self.cursor_hex = theme.cursor;
            self.ansi16 = theme.ansi16;
            self.bold_is_bright = theme.bold_is_bright;
        }
    }

    /// Resolves the live [`TerminalTheme`] for `<TerminalWidget>`.
    pub fn resolve_theme(&self, global_variant: ThemeVariant) -> TerminalTheme {
        let mut theme = TerminalTheme::from_preset(&self.theme_preset).unwrap_or_else(|| {
            match global_variant {
                ThemeVariant::Light => TerminalTheme::strata_daylight(),
                ThemeVariant::Dark | ThemeVariant::System => TerminalTheme::strata_obsidian(),
            }
        });
        theme.bold_is_bright = self.bold_is_bright;
        if self.use_custom_colors {
            if !self.fg_hex.trim().is_empty() {
                theme.foreground = self.fg_hex.trim().to_string();
            }
            if !self.bg_hex.trim().is_empty() {
                theme.background = self.bg_hex.trim().to_string();
            }
            if !self.cursor_hex.trim().is_empty() {
                theme.cursor = self.cursor_hex.trim().to_string();
            }
            theme.ansi16 = self.ansi16.clone();
        }
        theme
    }

    /// Effective scrollback cap (`100_000` when unlimited mode is enabled).
    pub fn effective_scrollback(&self) -> usize {
        if self.unlimited_scrollback {
            100_000
        } else {
            self.scrollback_lines.clamp(100, 100_000)
        }
    }

    /// Resolves the shell executable and arguments for spawning a PTY tab.
    pub fn resolve_shell_profile(&self) -> TerminalProfile {
        if let Some(ref custom) = self.custom_command {
            let mut parts = custom.split_whitespace();
            if let Some(prog) = parts.next() {
                let mut args: Vec<String> = parts.map(str::to_string).collect();
                if self.login_shell && !args.iter().any(|a| a == "-l" || a == "--login") {
                    args.push("-l".to_string());
                }
                return TerminalProfile::custom(self.id.clone(), self.name.clone(), prog, args);
            }
        }
        let mut base = TerminalProfile::default_profile();
        if self.login_shell && !base.args.iter().any(|a| a == "-l" || a == "--login") {
            base.args.push("-l".to_string());
        }
        base
    }
}

/// Complete desktop terminal configuration persisted on disk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalAppConfig {
    pub global: GlobalConfig,
    pub shortcuts: ShortcutsConfig,
    pub profiles: Vec<TerminalProfileConfig>,
    pub default_profile_id: String,
}

impl Default for TerminalAppConfig {
    fn default() -> Self {
        let default_profile = TerminalProfileConfig::default();
        let default_id = default_profile.id.clone();
        Self {
            global: GlobalConfig::default(),
            shortcuts: ShortcutsConfig::default(),
            profiles: vec![default_profile],
            default_profile_id: default_id,
        }
    }
}

impl TerminalAppConfig {
    pub fn config_path() -> PathBuf {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("strata-terminal").join("config.json");
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home)
            .join(".config")
            .join("strata-terminal")
            .join("config.json")
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        Self::load_from_path(&path).unwrap_or_default()
    }

    pub fn load_from_path(path: &Path) -> Result<Self, String> {
        let raw = fs::read_to_string(path).map_err(|e| format!("read config failed: {e}"))?;
        let mut cfg: Self =
            serde_json::from_str(&raw).map_err(|e| format!("parse config failed: {e}"))?;
        if cfg.profiles.is_empty() {
            cfg.profiles.push(TerminalProfileConfig::default());
        }
        if !cfg.profiles.iter().any(|p| p.id == cfg.default_profile_id) {
            cfg.default_profile_id = cfg.profiles[0].id.clone();
        }
        Ok(cfg)
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        self.save_to_path(&path)
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create config dir failed: {e}"))?;
        }
        let json =
            serde_json::to_string_pretty(self).map_err(|e| format!("serialize config failed: {e}"))?;
        let tmp = path.with_extension("json.tmp");
        fs::write(&tmp, json).map_err(|e| format!("write tmp config failed: {e}"))?;
        fs::rename(&tmp, path).map_err(|e| format!("atomic rename config failed: {e}"))?;
        Ok(())
    }

    pub fn default_profile(&self) -> &TerminalProfileConfig {
        self.profiles
            .iter()
            .find(|p| p.id == self.default_profile_id)
            .or_else(|| self.profiles.first())
            .expect("config always has at least one profile")
    }

    pub fn profile_by_id(&self, id: &str) -> &TerminalProfileConfig {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .unwrap_or_else(|| self.default_profile())
    }

    pub fn is_light_chrome(&self) -> bool {
        matches!(self.global.theme_variant, ThemeVariant::Light)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_terminal_app_config_atomic_json_roundtrip() {
        let mut cfg = TerminalAppConfig::default();
        cfg.global.theme_variant = ThemeVariant::Light;
        cfg.global.open_new_terminals_in = OpenNewTerminalIn::Window;
        cfg.shortcuts.find = "Ctrl+F".to_string();
        let mut alt = TerminalProfileConfig::default();
        alt.id = "dracula-dev".to_string();
        alt.name = "Dracula Dev".to_string();
        alt.apply_preset("dracula");
        alt.font_size = 15.0;
        alt.scrollback_lines = 10_000;
        cfg.profiles.push(alt);
        cfg.default_profile_id = "dracula-dev".to_string();

        let dir = std::env::temp_dir().join(format!(
            "strata_terminal_cfg_test_{}",
            std::process::id()
        ));
        let path = dir.join("config.json");
        cfg.save_to_path(&path).expect("save config");
        let loaded = TerminalAppConfig::load_from_path(&path).expect("load config");
        assert_eq!(cfg, loaded);
        assert_eq!(loaded.default_profile().name, "Dracula Dev");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_shortcut_matcher_and_formatter() {
        let m = Modifiers {
            ctrl: true,
            shift: true,
            alt: false,
            meta: false,
        };
        assert!(shortcut_matches("Ctrl+Shift+T", KeyCode::KeyT, m));
        assert!(!shortcut_matches("Ctrl+T", KeyCode::KeyT, m));
        assert!(shortcut_matches(
            "Ctrl++",
            KeyCode::Equals,
            Modifiers {
                ctrl: true,
                shift: false,
                alt: false,
                meta: false
            }
        ));
        assert!(shortcut_matches(
            "F11",
            KeyCode::F11,
            Modifiers::default()
        ));
        assert_eq!(
            format_key_combo(KeyCode::KeyF, m).as_deref(),
            Some("Ctrl+Shift+F")
        );
    }
}
