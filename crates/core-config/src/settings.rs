use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{paths, ConfigError};

pub const LANGUAGE_SYSTEM: &str = "system";
pub const LANGUAGE_CHINESE: &str = "zh";
pub const LANGUAGE_ENGLISH: &str = "en";

pub const THEME_SYSTEM: &str = "system";
pub const THEME_LIGHT: &str = "light";
pub const THEME_DARK: &str = "dark";

pub const DEFAULT_TERMINAL_FONT_SIZE: u32 = 13;
pub const MIN_TERMINAL_FONT_SIZE: u32 = 10;
pub const MAX_TERMINAL_FONT_SIZE: u32 = 24;
pub const DEFAULT_TERMINAL_SCROLLBACK: u32 = 5000;
pub const MIN_TERMINAL_SCROLLBACK: u32 = 1000;
pub const MAX_TERMINAL_SCROLLBACK: u32 = 50000;

fn default_auto_check_updates() -> bool {
    true
}

fn default_confirm_close_active() -> bool {
    true
}

fn default_theme() -> String {
    THEME_SYSTEM.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UISettings {
    pub version: u32,
    pub language: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    pub terminal_font_size: u32,
    pub terminal_scrollback: u32,
    #[serde(default)]
    pub terminal_font_family: String,
    #[serde(default)]
    pub terminal_copy_on_select: bool,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default = "default_confirm_close_active")]
    pub confirm_close_active: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_bounds: Option<WindowBounds>,
}

impl Default for UISettings {
    fn default() -> Self {
        Self {
            version: 1,
            language: LANGUAGE_SYSTEM.to_string(),
            theme: THEME_SYSTEM.to_string(),
            terminal_font_size: DEFAULT_TERMINAL_FONT_SIZE,
            terminal_scrollback: DEFAULT_TERMINAL_SCROLLBACK,
            terminal_font_family: String::new(),
            terminal_copy_on_select: false,
            auto_check_updates: true,
            close_to_tray: false,
            confirm_close_active: true,
            window_bounds: None,
        }
    }
}

/// Only fields submitted by this edit are changed. Window bounds are managed
/// independently by the native window lifecycle.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UISettingsPatch {
    pub language: Option<String>,
    pub theme: Option<String>,
    pub terminal_font_size: Option<u32>,
    pub terminal_scrollback: Option<u32>,
    pub terminal_font_family: Option<String>,
    pub terminal_copy_on_select: Option<bool>,
    pub auto_check_updates: Option<bool>,
    pub close_to_tray: Option<bool>,
    pub confirm_close_active: Option<bool>,
}

impl UISettingsPatch {
    pub fn apply(self, settings: &mut UISettings) {
        macro_rules! apply_fields {
            ($($field:ident),* $(,)?) => {
                $(if let Some(value) = self.$field { settings.$field = value; })*
            };
        }
        apply_fields!(
            language, theme, terminal_font_size, terminal_scrollback,
            terminal_font_family, terminal_copy_on_select, auto_check_updates,
            close_to_tray, confirm_close_active,
        );
    }
}

pub fn normalize_ui_language(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | LANGUAGE_SYSTEM => Some(LANGUAGE_SYSTEM),
        LANGUAGE_CHINESE => Some(LANGUAGE_CHINESE),
        LANGUAGE_ENGLISH => Some(LANGUAGE_ENGLISH),
        _ => None,
    }
}

pub fn normalize_ui_theme(value: &str) -> Option<&'static str> {
    match value.trim().to_ascii_lowercase().as_str() {
        "" | THEME_SYSTEM => Some(THEME_SYSTEM),
        THEME_LIGHT => Some(THEME_LIGHT),
        THEME_DARK => Some(THEME_DARK),
        _ => None,
    }
}

pub fn load_ui_settings() -> Result<UISettings, ConfigError> {
    let path = paths::default_settings_path().map_err(ConfigError::Path)?;
    load_ui_settings_file(&path)
}

pub fn load_ui_settings_file(path: &Path) -> Result<UISettings, ConfigError> {
    let raw = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(UISettings::default()),
        Err(err) => return Err(ConfigError::Io(err)),
    };
    if raw.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(UISettings::default());
    }
    let parsed: UISettings = match serde_json::from_slice(&raw) {
        Ok(v) => v,
        Err(_) => return Ok(UISettings::default()),
    };
    Ok(normalize_loaded(parsed))
}

pub fn save_ui_settings(settings: &UISettings) -> Result<(), ConfigError> {
    let path = paths::default_settings_path().map_err(ConfigError::Path)?;
    save_ui_settings_file(&path, settings)
}

pub fn save_ui_settings_file(path: &Path, settings: &UISettings) -> Result<(), ConfigError> {
    let _guard = crate::store::lock_config_file(path)?;
    persist_ui_settings_file(path, settings)
}

/// Atomically merge a settings change with the latest state on disk.
pub fn update_ui_settings_file(
    path: &Path,
    update: impl FnOnce(&mut UISettings),
) -> Result<UISettings, ConfigError> {
    let _guard = crate::store::lock_config_file(path)?;
    let mut settings = load_ui_settings_file(path)?;
    update(&mut settings);
    persist_ui_settings_file(path, &settings)?;
    Ok(normalize_loaded(settings))
}

fn persist_ui_settings_file(path: &Path, settings: &UISettings) -> Result<(), ConfigError> {
    let language = normalize_ui_language(&settings.language).ok_or_else(|| {
        ConfigError::InvalidSettings(format!("unsupported UI language {:?}", settings.language))
    })?;
    let theme = normalize_ui_theme(&settings.theme).ok_or_else(|| {
        ConfigError::InvalidSettings(format!("unsupported UI theme {:?}", settings.theme))
    })?;

    let mut normalized = settings.clone();
    normalized.version = 1;
    normalized.language = language.to_string();
    normalized.theme = theme.to_string();
    normalized.terminal_font_family = normalized.terminal_font_family.trim().to_string();
    if normalized.terminal_font_size == 0 {
        normalized.terminal_font_size = DEFAULT_TERMINAL_FONT_SIZE;
    }
    if !(MIN_TERMINAL_FONT_SIZE..=MAX_TERMINAL_FONT_SIZE).contains(&normalized.terminal_font_size) {
        return Err(ConfigError::InvalidSettings(format!(
            "terminal font size must be between {MIN_TERMINAL_FONT_SIZE} and {MAX_TERMINAL_FONT_SIZE}"
        )));
    }
    if normalized.terminal_scrollback == 0 {
        normalized.terminal_scrollback = DEFAULT_TERMINAL_SCROLLBACK;
    }
    if !(MIN_TERMINAL_SCROLLBACK..=MAX_TERMINAL_SCROLLBACK)
        .contains(&normalized.terminal_scrollback)
    {
        return Err(ConfigError::InvalidSettings(format!(
            "terminal scrollback must be between {MIN_TERMINAL_SCROLLBACK} and {MAX_TERMINAL_SCROLLBACK}"
        )));
    }

    crate::store::write_json_atomic(path, &normalized)
}

fn normalize_loaded(mut settings: UISettings) -> UISettings {
    settings.version = 1;
    settings.language = normalize_ui_language(&settings.language)
        .unwrap_or(LANGUAGE_SYSTEM)
        .to_string();
    settings.theme = normalize_ui_theme(&settings.theme)
        .unwrap_or(THEME_SYSTEM)
        .to_string();
    settings.terminal_font_family = settings.terminal_font_family.trim().to_string();
    settings.terminal_font_size = clamp_or_default(
        settings.terminal_font_size,
        DEFAULT_TERMINAL_FONT_SIZE,
        MIN_TERMINAL_FONT_SIZE,
        MAX_TERMINAL_FONT_SIZE,
    );
    settings.terminal_scrollback = clamp_or_default(
        settings.terminal_scrollback,
        DEFAULT_TERMINAL_SCROLLBACK,
        MIN_TERMINAL_SCROLLBACK,
        MAX_TERMINAL_SCROLLBACK,
    );
    settings
}

fn clamp_or_default(value: u32, fallback: u32, min: u32, max: u32) -> u32 {
    if value == 0 {
        fallback
    } else {
        value.clamp(min, max)
    }
}

#[cfg(test)]
mod patch_tests {
    use super::*;

    #[test]
    fn independent_settings_patches_preserve_all_updates_and_window_bounds() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let bounds = WindowBounds { x: 10, y: 20, width: 1024, height: 768, maximized: false };
        let barrier = std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            for update in [ThemeOrBounds::Theme, ThemeOrBounds::Font, ThemeOrBounds::Bounds] {
                let path = &path;
                let barrier = &barrier;
                let bounds = &bounds;
                scope.spawn(move || {
                    barrier.wait();
                    update_ui_settings_file(path, |settings| match update {
                        ThemeOrBounds::Theme => UISettingsPatch { theme: Some("dark".into()), ..Default::default() }.apply(settings),
                        ThemeOrBounds::Font => UISettingsPatch { terminal_font_size: Some(16), ..Default::default() }.apply(settings),
                        ThemeOrBounds::Bounds => settings.window_bounds = Some(bounds.clone()),
                    }).unwrap();
                });
            }
        });
        let settings = load_ui_settings_file(&path).unwrap();
        assert_eq!(settings.theme, "dark");
        assert_eq!(settings.terminal_font_size, 16);
        assert_eq!(settings.window_bounds, Some(bounds));
    }

    enum ThemeOrBounds { Theme, Font, Bounds }
}
