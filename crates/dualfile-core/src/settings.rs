fn default_pane_tint_strength() -> u8 {
    100
}
use crate::connections::{validate_connections, ConnectionProfile, MAX_CONNECTIONS};
use crate::error::{from_io, Error, Result};
use crate::plugins::{validate_plugins, PluginEntry, MAX_PLUGINS};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static TEMP: AtomicU64 = AtomicU64::new(0);
static REPORTED: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, u64>>> =
    std::sync::OnceLock::new();
/// Version 2 added `connections` (server profiles), version 3 `plugins` (confirmed plugins),
/// version 4 the SSH transport (old profiles default to Builtin), version 5 checksum policy, version 6 system mount profiles (optional system_url).
/// Version 7 added the thumbnail settings (`thumb_*`).
/// Version 8 added the exclusion rules.
/// Version 9 added the sort rules.
/// Version 10 added the external tools and the toolbar buttons.
/// Older files load unchanged with empty lists and are rewritten as the current version on
/// the next save.
pub const SETTINGS_VERSION: u32 = 10;
/// Choices for `thumb_size` (small, medium, large).
pub const THUMB_SIZES: [&str; 3] = ["s", "m", "l"];
/// Allowed values of `thumb_max_file_mb`: the largest image file read for a thumbnail.
pub const THUMB_MAX_FILE_MB: [u32; 3] = [64, 256, 1024];
/// Choices for `thumb_remote`: thumbnails on remote locations (ask / never / always).
pub const THUMB_REMOTE_MODES: [&str; 3] = ["ask", "never", "always"];
/// Range and step of `thumb_cache_limit_mb`.
pub const THUMB_CACHE_LIMIT_MB: std::ops::RangeInclusive<u32> = 128..=8192;
pub const THUMB_CACHE_LIMIT_STEP: u32 = 128;
/// True for an allowed `thumb_cache_limit_mb` (128 to 8192 in steps of 128).
pub fn valid_thumb_cache_limit(mb: u32) -> bool {
    THUMB_CACHE_LIMIT_MB.contains(&mb) && mb.is_multiple_of(THUMB_CACHE_LIMIT_STEP)
}
pub const TITLE_BARS: [&str; 3] = ["auto", "system", "custom"];
/// Choices for `settings_window_size_mode`.
pub const SETTINGS_WINDOW_SIZE_MODES: [&str; 3] = ["ask", "always", "never"];
/// Smallest and largest remembered settings-window size (logical px); the minimum equals the
/// window's own minimum size.
pub const SETTINGS_WINDOW_MIN: (u32, u32) = (520, 420);
pub const SETTINGS_WINDOW_MAX: (u32, u32) = (16384, 16384);
/// Optional predicates combined with the text filter.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct FilterChips {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
}
impl FilterChips {
    pub fn is_valid(&self) -> bool {
        self.groups.len() <= 12
            && self.groups.iter().all(|v| {
                [
                    "folder", "image", "audio", "video", "document", "archive", "code", "other",
                    "font", "model3d", "data", "program",
                ]
                .contains(&v.as_str())
            })
            && self
                .size
                .as_ref()
                .is_none_or(|v| ["small", "medium", "large"].contains(&v.as_str()))
            && self
                .modified
                .as_ref()
                .is_none_or(|v| ["today", "week", "month", "year"].contains(&v.as_str()))
            && self.extensions.len() <= 20
            && self.extensions.iter().all(|v| {
                !v.is_empty()
                    && v.chars().count() <= 16
                    && v.chars()
                        .all(|c| !c.is_whitespace() && ![',', '.', '/', '\\'].contains(&c))
            })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SavedFilter {
    pub id: String,
    pub name: String,
    pub text: String,
    pub chips: FilterChips,
}
impl SavedFilter {
    pub fn is_valid(&self) -> bool {
        !self.id.trim().is_empty()
            && !self.name.trim().is_empty()
            && self.name.chars().count() <= 60
            && self.name == self.name.trim()
            && self.chips.is_valid()
    }
}
pub fn valid_saved_filters(filters: &[SavedFilter]) -> bool {
    let mut ids = std::collections::HashSet::new();
    filters.len() <= 50 && filters.iter().all(|f| f.is_valid() && ids.insert(&f.id))
}

pub const MAX_TOOLBAR_BUTTONS: usize = 20;
/// Own toolbar button; the position in the list is the position in the toolbar. An empty
/// `text` shows the translated command title. Unknown commands and icons are valid, the UI
/// shows a placeholder for them.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ToolbarButton {
    pub command: String,
    pub text: String,
    pub icon: String,
}
impl ToolbarButton {
    /// `command` may hold a bookmark path, so line breaks are allowed there. The UI applies the
    /// same rule (`validCommandId`), otherwise one button would block saving all settings.
    pub fn is_valid(&self) -> bool {
        !self.command.is_empty()
            && self.command.len() <= 4200
            && !self.command.contains('\0')
            && self.text.chars().count() <= 40
            && !self.text.chars().any(char::is_control)
            && (1..=32).contains(&self.icon.len())
            && self.icon.bytes().all(|b| b.is_ascii_alphanumeric())
    }
}
pub fn valid_toolbar_buttons(buttons: &[ToolbarButton]) -> bool {
    buttons.len() <= MAX_TOOLBAR_BUTTONS && buttons.iter().all(ToolbarButton::is_valid)
}

/// Window size in logical pixels; 0 x 0 stands for "none".
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}
impl WindowSize {
    /// 0 x 0 (nothing remembered) or both values within the allowed range.
    pub fn is_valid(&self) -> bool {
        (self.width == 0 && self.height == 0)
            || ((SETTINGS_WINDOW_MIN.0..=SETTINGS_WINDOW_MAX.0).contains(&self.width)
                && (SETTINGS_WINDOW_MIN.1..=SETTINGS_WINDOW_MAX.1).contains(&self.height))
    }
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RightButton {
    #[default]
    Menu,
    Mark,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TransferReview {
    #[default]
    Conflicts,
    Always,
    Never,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub transfer_review: TransferReview,
    pub version: u32,
    pub verify_policy: crate::ops::VerifyPolicy,
    pub theme: String,
    pub accent: String,
    #[serde(default)]
    pub accent_automatic: bool,
    pub show_parent_entry: bool,
    pub show_mount_banner: bool,
    /// Ask before an executable file is started.
    pub confirm_run: bool,
    pub right_button: RightButton,
    pub spring_load: bool,
    pub spring_load_delay_ms: u32,
    /// Tile size of the thumbnail view: "s", "m" or "l".
    pub thumb_size: String,
    /// Remember view mode and size per folder (UI-side storage).
    pub thumb_remember_view: bool,
    /// Largest image file (MB) that is read for a thumbnail: 64, 256 or 1024.
    pub thumb_max_file_mb: u32,
    /// Thumbnails on remote locations: "ask", "never" or "always".
    pub thumb_remote: String,
    /// Upper limit of the thumbnail cache in MB (128 to 8192, steps of 128).
    pub thumb_cache_limit_mb: u32,
    pub terminal_height: u32,
    /// Which shell the embedded terminal launches: "auto" (fish with suggestions
    /// when installed, else bash/sh), "bash" (always plain bash/sh), or "login"
    /// (the user's own `$SHELL` with their config, prompt and greeting).
    pub terminal_shell: String,
    /// Terminal colour scheme: "theme" (from the active design), "classic", "green", "amber",
    /// "light" or "custom" (uses `terminal_bg`/`terminal_fg`).
    pub terminal_colors: String,
    /// Only used when `terminal_colors` is "custom"; `#rrggbb`.
    pub terminal_bg: String,
    pub terminal_fg: String,
    pub check_updates_on_start: bool,
    pub tray_enabled: bool,
    pub title_bar: String,
    pub start_menu_prompted: bool,
    pub start_menu_prompt_count: u8,
    /// The one-time "start with the system?" question was answered (or the choice was made
    /// in the settings). The mode itself is not stored: the autostart entry on disk is.
    pub autostart_prompted: bool,
    pub dismissed_update_version: String,
    pub last_update_check: Option<String>,
    pub last_seen_version: Option<String>,

    pub sidebar_mode: String,
    pub sidebar_width: u16,
    pub sidebar_collapsed: Vec<String>,
    pub sidebar_hidden: Vec<String>,
    pub sidebar_discovery: bool,
    /// Whether the settings window remembers its size: "ask" (question on closing, default),
    /// "always" or "never".
    pub settings_window_size_mode: String,
    /// Remembered inner size (logical px) of the settings window; 0 x 0 means nothing remembered
    /// (standard size). One value, so it always changes and is patched as a whole. The position
    /// is deliberately never stored.
    pub settings_window_size: WindowSize,
    pub density: String,
    pub font_size: u8,
    /// Text weight of the interface: "normal" (default) or "bold".
    pub font_weight: String,
    pub language: String,
    pub exclusions: crate::exclude::ExclusionSettings,
    pub sort: crate::sort::SortSettings,
    pub saved_filters: Vec<SavedFilter>,
    pub external_tools: Vec<crate::external_tool::ExternalTool>,
    pub toolbar_buttons: Vec<ToolbarButton>,
    pub bookmarks: Vec<Bookmark>,
    pub session: Session,
    /// Server connection profiles. They hold no password; secrets live in the keychain or
    /// the session memory (see `dualfile-remote::secret_store`).
    pub connections: Vec<ConnectionProfile>,
    /// Plugins the user confirmed (pinned manifest hash and granted options; no secrets).
    pub plugins: Vec<PluginEntry>,
    /// Show a separate file-extension column in the list (off by default).
    pub extension_column: bool,
    #[serde(default)]
    pub show_permissions_column: bool,
    pub show_uid_column: bool,
    pub show_gid_column: bool,
    #[serde(default = "default_pane_tint_strength")]
    pub pane_tint_strength: u8,
    /// Optional tint colour (hex) per window; empty means no tint.
    pub pane_color_left: String,
    pub pane_color_right: String,
    /// User-remapped keyboard shortcuts (command id → key spec); empty means all defaults.
    pub keybindings: BTreeMap<String, String>,
    /// Custom file-list column widths (px); empty fields mean the default width.
    pub column_widths: ColumnWidths,
    pub owner_column_widths: ColumnWidths,
    pub column_order: BTreeMap<String, Vec<String>>,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct ColumnWidths {
    /// Widths (px) of the three fixed columns in the normal view: size, type, modified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normal: Option<[u16; 3]>,
    /// Widths (px) of the three fixed columns in the extension-split view: ext, size, modified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ext: Option<[u16; 3]>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            transfer_review: TransferReview::default(),
            verify_policy: crate::ops::VerifyPolicy::Auto,
            theme: "schiefer".into(),
            accent: "#4f8cff".into(),
            accent_automatic: true,
            show_parent_entry: true,
            show_mount_banner: true,
            confirm_run: true,
            right_button: RightButton::default(),
            spring_load: true,
            spring_load_delay_ms: 1250,
            thumb_size: "m".into(),
            thumb_remember_view: true,
            thumb_max_file_mb: 256,
            thumb_remote: "ask".into(),
            thumb_cache_limit_mb: 512,
            terminal_height: 260,
            terminal_shell: "login".into(),
            terminal_colors: "green".into(),
            terminal_bg: "#102030".into(),
            terminal_fg: "#f0e6d2".into(),
            check_updates_on_start: true,
            tray_enabled: false,
            title_bar: "auto".into(),
            start_menu_prompted: false,
            start_menu_prompt_count: 0,
            autostart_prompted: false,
            dismissed_update_version: String::new(),
            last_update_check: None,
            last_seen_version: None,

            sidebar_mode: "full".into(),
            sidebar_width: 210,
            sidebar_collapsed: Vec::new(),
            sidebar_hidden: Vec::new(),
            sidebar_discovery: false,
            settings_window_size_mode: "ask".into(),
            settings_window_size: WindowSize::default(),
            density: "normal".into(),
            font_size: 14,
            font_weight: "normal".into(),
            language: "auto".into(),
            exclusions: Default::default(),
            sort: Default::default(),
            saved_filters: vec![],
            external_tools: vec![],
            toolbar_buttons: vec![],
            bookmarks: vec![],
            session: Session::default(),
            connections: vec![],
            plugins: vec![],
            extension_column: false,
            show_permissions_column: false,
            show_uid_column: false,
            show_gid_column: false,
            pane_tint_strength: 100,
            pane_color_left: String::new(),
            pane_color_right: String::new(),
            keybindings: BTreeMap::new(),
            column_widths: ColumnWidths::default(),
            owner_column_widths: ColumnWidths::default(),
            column_order: BTreeMap::new(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Bookmark {
    pub name: String,
    pub path: String,
    pub color: String,
    pub order: u32,
}
impl Default for Bookmark {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: String::new(),
            color: "#4f8cff".into(),
            order: 0,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Session {
    pub windows: Vec<WindowSession>,
    pub active_window: usize,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            windows: vec![WindowSession::default(), WindowSession::default()],
            active_window: 0,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct WindowSession {
    pub tabs: Vec<Tab>,
    pub active_tab: usize,
}
impl Default for WindowSession {
    fn default() -> Self {
        Self {
            tabs: vec![Tab::default()],
            active_tab: 0,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Tab {
    pub path: String,
    pub sort: String,
    pub filter: String,
    #[serde(
        rename = "lockRoot",
        deserialize_with = "read_lock_root",
        skip_serializing_if = "Option::is_none"
    )]
    pub lock_root: Option<String>,
}

// Ein Typfehler der optionalen Sperre darf nicht die gesamte Sitzung verwerfen.
// Wie eine leere Wurzel behandeln, damit die Validierung die Reparatur meldet.
fn read_lock_root<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Ok(match serde_json::Value::deserialize(d)? {
        serde_json::Value::Null => None,
        serde_json::Value::String(root) => Some(root),
        _ => Some(String::new()),
    })
}

/// Neben lokalen Pfaden sind Archivorte und gespeicherte Verbindungsprofile
/// dauerhaft gültig. Die Parser kennen die jeweiligen Präfixe und Pfadregeln.
pub fn valid_lock_root(root: &str) -> bool {
    use crate::vfs::{parse_ipc_path, Scheme};
    !root.contains('\0')
        && (Path::new(root).is_absolute()
            || crate::connections::parse_profile_path(root).is_ok()
            || parse_ipc_path(root).is_ok_and(|path| path.scheme() == Scheme::Archive))
}

impl Default for Tab {
    fn default() -> Self {
        Self {
            path: String::new(),
            sort: "name".into(),
            filter: String::new(),
            lock_root: None,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    Fresh,
    Loaded,
    Repaired(Vec<String>),
    RecoveredFromCorrupt,
    NewerVersion(u32),
    Migrated { from: u32, to: u32 },
}
/// Ordner der Einstellungen: `$XDG_CONFIG_HOME/dualfile`, sonst
/// `~/.config/dualfile`. Leere oder relative `XDG_CONFIG_HOME` gelten laut
/// XDG-Spezifikation als nicht gesetzt.
pub fn config_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(p);
        if p.is_absolute() {
            return p.join("dualfile");
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config/dualfile")
}

/// Cache folder of the app (`$XDG_CACHE_HOME/dualfile`, else `~/.cache/dualfile`); previews
/// and other re-creatable data live here, never in the configuration folder. Empty or
/// relative `XDG_CACHE_HOME` counts as unset (XDG specification).
pub fn cache_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("XDG_CACHE_HOME") {
        let p = PathBuf::from(p);
        if p.is_absolute() {
            return p.join("dualfile");
        }
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".cache/dualfile")
}

const DENSITIES: [&str; 3] = ["compact", "normal", "comfortable"];
const FONT_WEIGHTS: [&str; 2] = ["normal", "bold"];
const FONT_SIZES: std::ops::RangeInclusive<u8> = 8..=32;

/// Version 0 (vor der Einführung von `version`): Akzent hieß `accent_color`
/// und Lesezeichen waren eine bloße Liste von Pfaden. Wird in das v1-Format
/// umgeschrieben; bereits vorhandene v1-Felder haben Vorrang.
fn migrate_v0(obj: &mut serde_json::Map<String, serde_json::Value>) {
    use serde_json::{json, Value};
    if let Some(old) = obj.remove("accent_color") {
        obj.entry("accent").or_insert(old);
    }
    if let Some(Value::Array(items)) = obj.get_mut("bookmarks") {
        for (i, item) in items.iter_mut().enumerate() {
            if let Value::String(path) = item {
                let name = Path::new(path.as_str())
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.clone());
                *item = json!({ "name": name, "path": path.clone(), "order": i });
            }
        }
    }
    obj.insert("version".into(), json!(1));
}

/// Drops only broken entries; a missing field is an empty list without a notice.
fn load_toolbar_buttons(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    fixes: &mut Vec<String>,
) -> Vec<ToolbarButton> {
    let Some(value) = obj.remove("toolbar_buttons") else {
        return Vec::new();
    };
    let items = value.as_array().cloned();
    let total = items.as_ref().map(Vec::len);
    let buttons: Vec<_> = items
        .unwrap_or_default()
        .into_iter()
        .filter_map(|item| serde_json::from_value::<ToolbarButton>(item).ok())
        .filter(ToolbarButton::is_valid)
        .take(MAX_TOOLBAR_BUTTONS)
        .collect();
    if total != Some(buttons.len()) {
        fixes.push("toolbar_buttons".into());
    }
    buttons
}

/// Liest ein Feld; fehlt es, gilt der Standardwert ohne Meldung, hat es den
/// falschen Typ, gilt der Standardwert mit Meldung.
fn load_saved_filters(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    fixes: &mut Vec<String>,
) -> Vec<SavedFilter> {
    let Some(value) = obj.remove("saved_filters") else {
        return Vec::new();
    };
    let mut result = Vec::new();
    let mut repaired = false;
    if let serde_json::Value::Array(items) = value {
        for item in items {
            let Ok(mut filter) = serde_json::from_value::<SavedFilter>(item) else {
                repaired = true;
                continue;
            };
            let trimmed = filter.name.trim().to_owned();
            repaired |= trimmed != filter.name;
            filter.name = trimmed;
            if result.len() >= 50
                || !filter.is_valid()
                || result.iter().any(|f: &SavedFilter| f.id == filter.id)
            {
                repaired = true;
            } else {
                result.push(filter);
            }
        }
    } else {
        repaired = true;
    }
    if repaired {
        fixes.push("saved_filters".into());
    }
    result
}

fn field<T: serde::de::DeserializeOwned>(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    key: &str,
    fallback: T,
    fixes: &mut Vec<String>,
) -> T {
    match obj.remove(key) {
        None => fallback,
        Some(v) => serde_json::from_value(v).unwrap_or_else(|_| {
            fixes.push(key.to_string());
            fallback
        }),
    }
}

/// Reads the profile list. A profile that is unusable (wrong type, invalid values, a name or
/// id that is already taken, beyond the limit) is dropped and reported; the others stay.
fn load_connections(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    fixes: &mut Vec<String>,
) -> Vec<ConnectionProfile> {
    let items = match obj.remove("connections") {
        None => return Vec::new(),
        Some(serde_json::Value::Array(items)) => items,
        Some(_) => {
            fixes.push("connections".into());
            return Vec::new();
        }
    };
    let mut kept: Vec<ConnectionProfile> = Vec::new();
    for item in items {
        let usable = serde_json::from_value::<ConnectionProfile>(item)
            .ok()
            .filter(|profile| {
                kept.len() < MAX_CONNECTIONS
                    && validate_connections(&[kept.clone(), vec![profile.clone()]].concat()).is_ok()
            });
        match usable {
            Some(profile) => kept.push(profile),
            None => {
                if !fixes.iter().any(|f| f == "connections") {
                    fixes.push("connections".into());
                }
            }
        }
    }
    kept
}

/// Reads the plugin list. An entry that is unusable (wrong type, invalid values, a duplicate
/// id, beyond the limit) is dropped and reported; the others stay.
fn load_plugins(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    fixes: &mut Vec<String>,
) -> Vec<PluginEntry> {
    let items = match obj.remove("plugins") {
        None => return Vec::new(),
        Some(serde_json::Value::Array(items)) => items,
        Some(_) => {
            fixes.push("plugins".into());
            return Vec::new();
        }
    };
    let mut kept: Vec<PluginEntry> = Vec::new();
    for item in items {
        let usable = serde_json::from_value::<PluginEntry>(item)
            .ok()
            .filter(|entry| {
                kept.len() < MAX_PLUGINS
                    && validate_plugins(&[kept.clone(), vec![entry.clone()]].concat()).is_ok()
            });
        match usable {
            Some(entry) => kept.push(entry),
            None => {
                if !fixes.iter().any(|f| f == "plugins") {
                    fixes.push("plugins".into());
                }
            }
        }
    }
    kept
}

pub fn load(dir: impl AsRef<Path>) -> (Settings, LoadOutcome) {
    load_with_diagnostics(dir, |_| {})
}

/// The application supplies its existing logger; core has no logging dependency.
pub fn load_with_diagnostics(
    dir: impl AsRef<Path>,
    mut report: impl FnMut(&str),
) -> (Settings, LoadOutcome) {
    let path = dir.as_ref().join("settings.json");
    let data = match fs::read(&path) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return (Settings::default(), LoadOutcome::Fresh)
        }
        // Nicht lesbar (z. B. Rechte): nichts sichern, Datei bleibt unberührt.
        Err(_) => return (Settings::default(), LoadOutcome::RecoveredFromCorrupt),
    };
    let mut obj = match serde_json::from_slice::<serde_json::Value>(&data) {
        Ok(serde_json::Value::Object(o)) => o,
        _ => {
            backup(&path);
            return (Settings::default(), LoadOutcome::RecoveredFromCorrupt);
        }
    };
    let version = match obj.get("version") {
        None => 0,
        Some(v) => match v.as_u64().and_then(|n| u32::try_from(n).ok()) {
            Some(n) => n,
            None => {
                backup(&path);
                return (Settings::default(), LoadOutcome::RecoveredFromCorrupt);
            }
        },
    };
    if version > SETTINGS_VERSION {
        return (
            Settings {
                version,
                ..Settings::default()
            },
            LoadOutcome::NewerVersion(version),
        );
    }
    let migrated = version < SETTINGS_VERSION;
    if version == 0 {
        migrate_v0(&mut obj);
    }

    let d = Settings::default();
    let mut fixes: Vec<String> = Vec::new();
    let tint_strength = field::<i64>(&mut obj, "pane_tint_strength", 100, &mut fixes);
    if !(80..=100).contains(&tint_strength) {
        fixes.push("pane_tint_strength".into());
    }
    let spring_delay = field::<i64>(&mut obj, "spring_load_delay_ms", 1250, &mut fixes);
    if !(500..=3000).contains(&spring_delay) {
        fixes.push("spring_load_delay_ms".into());
    }
    let legacy_owners = field(&mut obj, "show_owner_columns", false, &mut fixes);
    let mut s = Settings {
        version: SETTINGS_VERSION,
        transfer_review: field(&mut obj, "transfer_review", d.transfer_review, &mut fixes),
        verify_policy: field(&mut obj, "verify_policy", d.verify_policy, &mut fixes),
        theme: field(&mut obj, "theme", d.theme.clone(), &mut fixes),
        accent: field(&mut obj, "accent", d.accent.clone(), &mut fixes),
        accent_automatic: field(&mut obj, "accent_automatic", false, &mut fixes),
        spring_load: field(&mut obj, "spring_load", true, &mut fixes),
        spring_load_delay_ms: spring_delay.clamp(500, 3000) as u32,
        show_parent_entry: field(&mut obj, "show_parent_entry", true, &mut fixes),
        show_mount_banner: field(&mut obj, "show_mount_banner", true, &mut fixes),
        right_button: field(&mut obj, "right_button", d.right_button, &mut fixes),
        confirm_run: field(&mut obj, "confirm_run", true, &mut fixes),
        thumb_size: field(&mut obj, "thumb_size", d.thumb_size.clone(), &mut fixes),
        thumb_remember_view: field(&mut obj, "thumb_remember_view", true, &mut fixes),
        thumb_max_file_mb: field(&mut obj, "thumb_max_file_mb", 256, &mut fixes),
        thumb_remote: field(&mut obj, "thumb_remote", d.thumb_remote.clone(), &mut fixes),
        thumb_cache_limit_mb: field(&mut obj, "thumb_cache_limit_mb", 512, &mut fixes),
        terminal_height: field(&mut obj, "terminal_height", 260, &mut fixes),
        terminal_shell: field(
            &mut obj,
            "terminal_shell",
            d.terminal_shell.clone(),
            &mut fixes,
        ),
        terminal_colors: field(
            &mut obj,
            "terminal_colors",
            d.terminal_colors.clone(),
            &mut fixes,
        ),
        terminal_bg: field(&mut obj, "terminal_bg", d.terminal_bg.clone(), &mut fixes),
        terminal_fg: field(&mut obj, "terminal_fg", d.terminal_fg.clone(), &mut fixes),
        check_updates_on_start: field(&mut obj, "check_updates_on_start", true, &mut fixes),
        title_bar: field(&mut obj, "title_bar", d.title_bar.clone(), &mut fixes),
        tray_enabled: field(&mut obj, "tray_enabled", false, &mut fixes),
        start_menu_prompted: field(&mut obj, "start_menu_prompted", false, &mut fixes),
        start_menu_prompt_count: field(&mut obj, "start_menu_prompt_count", 0, &mut fixes),
        autostart_prompted: field(&mut obj, "autostart_prompted", false, &mut fixes),
        dismissed_update_version: field(
            &mut obj,
            "dismissed_update_version",
            String::new(),
            &mut fixes,
        ),
        last_update_check: field(&mut obj, "last_update_check", None, &mut fixes),
        last_seen_version: field(&mut obj, "last_seen_version", None, &mut fixes),

        sidebar_mode: field(&mut obj, "sidebar_mode", "full".into(), &mut fixes),
        sidebar_width: field(&mut obj, "sidebar_width", 210, &mut fixes),
        sidebar_collapsed: field(&mut obj, "sidebar_collapsed", Vec::new(), &mut fixes),
        sidebar_hidden: field(&mut obj, "sidebar_hidden", Vec::new(), &mut fixes),
        sidebar_discovery: field(&mut obj, "sidebar_discovery", false, &mut fixes),
        settings_window_size_mode: field(
            &mut obj,
            "settings_window_size_mode",
            d.settings_window_size_mode.clone(),
            &mut fixes,
        ),
        settings_window_size: field(
            &mut obj,
            "settings_window_size",
            WindowSize::default(),
            &mut fixes,
        ),
        density: field(&mut obj, "density", d.density.clone(), &mut fixes),
        font_size: field(&mut obj, "font_size", d.font_size, &mut fixes),
        font_weight: field(&mut obj, "font_weight", d.font_weight.clone(), &mut fixes),
        language: field(&mut obj, "language", d.language.clone(), &mut fixes),
        exclusions: obj
            .remove("exclusions")
            .map_or_else(Default::default, |value| {
                let (settings, repaired) = crate::exclude::ExclusionSettings::repair(value);
                if repaired {
                    fixes.push("exclusions".into());
                }
                settings
            }),
        sort: obj.remove("sort").map_or_else(Default::default, |value| {
            let (sort, repaired) = crate::sort::SortSettings::repair(value);
            if repaired {
                fixes.push("sort".into());
            }
            sort
        }),
        saved_filters: load_saved_filters(&mut obj, &mut fixes),
        external_tools: obj.remove("external_tools").map_or_else(Vec::new, |value| {
            let (tools, repaired) = crate::external_tool::repair_tools(value);
            if repaired {
                fixes.push("external_tools".into());
            }
            tools
        }),
        toolbar_buttons: load_toolbar_buttons(&mut obj, &mut fixes),
        bookmarks: field(&mut obj, "bookmarks", d.bookmarks.clone(), &mut fixes),
        session: field(&mut obj, "session", d.session.clone(), &mut fixes),
        connections: Vec::new(),
        plugins: Vec::new(),
        show_permissions_column: field(
            &mut obj,
            "show_permissions_column",
            legacy_owners,
            &mut fixes,
        ),
        show_uid_column: field(&mut obj, "show_uid_column", legacy_owners, &mut fixes),
        show_gid_column: field(&mut obj, "show_gid_column", legacy_owners, &mut fixes),
        pane_tint_strength: tint_strength.clamp(80, 100) as u8,
        extension_column: field(&mut obj, "extension_column", d.extension_column, &mut fixes),
        keybindings: field(&mut obj, "keybindings", d.keybindings.clone(), &mut fixes),
        owner_column_widths: field(
            &mut obj,
            "owner_column_widths",
            d.owner_column_widths.clone(),
            &mut fixes,
        ),
        column_order: field(&mut obj, "column_order", d.column_order.clone(), &mut fixes),
        column_widths: field(
            &mut obj,
            "column_widths",
            d.column_widths.clone(),
            &mut fixes,
        ),
        pane_color_left: field(
            &mut obj,
            "pane_color_left",
            d.pane_color_left.clone(),
            &mut fixes,
        ),
        pane_color_right: field(
            &mut obj,
            "pane_color_right",
            d.pane_color_right.clone(),
            &mut fixes,
        ),
    };
    if s.last_seen_version
        .as_deref()
        .is_some_and(|v| !valid_seen_version(v))
    {
        s.last_seen_version = None;
        fixes.push("last_seen_version".into());
    }
    if !["hidden", "icons", "full"].contains(&s.sidebar_mode.as_str()) {
        s.sidebar_mode = "full".into();
        fixes.push("sidebar_mode".into());
    }
    if !(160..=400).contains(&s.sidebar_width) {
        s.sidebar_width = s.sidebar_width.clamp(160, 400);
        fixes.push("sidebar_width".into());
    }
    if !TITLE_BARS.contains(&s.title_bar.as_str()) {
        s.title_bar = d.title_bar.clone();
        fixes.push("title_bar".into());
    }
    if !SETTINGS_WINDOW_SIZE_MODES.contains(&s.settings_window_size_mode.as_str()) {
        s.settings_window_size_mode = d.settings_window_size_mode.clone();
        fixes.push("settings_window_size_mode".into());
    }
    if !s.settings_window_size.is_valid() {
        s.settings_window_size = WindowSize::default();
        fixes.push("settings_window_size".into());
    }
    let before = s.sidebar_collapsed.len();
    s.sidebar_collapsed
        .retain(|v| SIDEBAR_SECTIONS.contains(&v.as_str()));
    s.sidebar_collapsed.truncate(8);
    if s.sidebar_collapsed.len() != before {
        fixes.push("sidebar_collapsed".into());
    }
    let before = s.sidebar_hidden.len();
    s.sidebar_hidden.retain(|v| valid_sidebar_key(v));
    s.sidebar_hidden.truncate(500);
    if s.sidebar_hidden.len() != before {
        fixes.push("sidebar_hidden".into());
    }
    s.connections = load_connections(&mut obj, &mut fixes);
    s.plugins = load_plugins(&mut obj, &mut fixes);
    let bad = |ok: bool, name: &str, fixes: &mut Vec<String>| {
        if !ok && !fixes.iter().any(|f| f == name) {
            fixes.push(name.to_string());
        }
        ok
    };
    if !bad(valid_theme(&s.theme), "theme", &mut fixes) {
        s.theme = d.theme.clone();
    }
    if !bad(valid_color(&s.accent), "accent", &mut fixes) {
        s.accent = d.accent.clone();
    }
    if !bad(
        DENSITIES.contains(&s.density.as_str()),
        "density",
        &mut fixes,
    ) {
        s.density = d.density.clone();
    }
    if !bad(FONT_SIZES.contains(&s.font_size), "font_size", &mut fixes) {
        s.font_size = d.font_size;
    }
    if !bad(
        FONT_WEIGHTS.contains(&s.font_weight.as_str()),
        "font_weight",
        &mut fixes,
    ) {
        s.font_weight = d.font_weight.clone();
    }
    if !bad(
        ["de", "en", "auto"].contains(&s.language.as_str()),
        "language",
        &mut fixes,
    ) {
        s.language = d.language.clone();
    }
    if !bad(
        ["auto", "bash", "login"].contains(&s.terminal_shell.as_str()),
        "terminal_shell",
        &mut fixes,
    ) {
        s.terminal_shell = d.terminal_shell.clone();
    }
    if !bad(
        ["theme", "classic", "green", "amber", "light", "custom"]
            .contains(&s.terminal_colors.as_str()),
        "terminal_colors",
        &mut fixes,
    ) {
        s.terminal_colors = d.terminal_colors.clone();
    }
    if !bad(
        THUMB_SIZES.contains(&s.thumb_size.as_str()),
        "thumb_size",
        &mut fixes,
    ) {
        s.thumb_size = d.thumb_size.clone();
    }
    if !bad(
        THUMB_MAX_FILE_MB.contains(&s.thumb_max_file_mb),
        "thumb_max_file_mb",
        &mut fixes,
    ) {
        s.thumb_max_file_mb = d.thumb_max_file_mb;
    }
    if !bad(
        THUMB_REMOTE_MODES.contains(&s.thumb_remote.as_str()),
        "thumb_remote",
        &mut fixes,
    ) {
        s.thumb_remote = d.thumb_remote.clone();
    }
    if !bad(
        valid_thumb_cache_limit(s.thumb_cache_limit_mb),
        "thumb_cache_limit_mb",
        &mut fixes,
    ) {
        s.thumb_cache_limit_mb = d.thumb_cache_limit_mb;
    }
    if !bad(valid_color(&s.terminal_bg), "terminal_bg", &mut fixes) {
        s.terminal_bg = d.terminal_bg.clone();
    }
    if !bad(valid_color(&s.terminal_fg), "terminal_fg", &mut fixes) {
        s.terminal_fg = d.terminal_fg.clone();
    }
    for b in &mut s.bookmarks {
        if !bad(valid_color(&b.color), "bookmarks.color", &mut fixes) {
            b.color = Bookmark::default().color;
        }
    }
    if s.session.windows.is_empty() {
        fixes.push("session: no windows (windows=0)".into());
        s.session = Session::default();
    } else if s.session.active_window >= s.session.windows.len() {
        fixes.push(format!(
            "session: active_window={} outside windows (windows={})",
            s.session.active_window,
            s.session.windows.len()
        ));
        s.session.active_window = 0;
    }
    for (index, w) in s.session.windows.iter_mut().enumerate() {
        for (i, tab) in w.tabs.iter_mut().enumerate() {
            if tab
                .lock_root
                .as_deref()
                .is_some_and(|root| !valid_lock_root(root))
            {
                tab.lock_root = None;
                fixes.push(format!("session: window {index} tab {i} invalid lockRoot"));
            }
        }
        let count = w.tabs.len();
        if count == 0 {
            fixes.push(format!("session: window {index} has no tabs (tabs=0)"));
            w.tabs.push(Tab::default());
            w.active_tab = 0;
        } else if w.active_tab >= count {
            fixes.push(format!(
                "session: window {index} active_tab={} outside tabs (tabs={count})",
                w.active_tab
            ));
            w.active_tab = 0;
        }
    }

    if !fixes.is_empty() {
        // Repeated reads (including thumbnail batches) must not repeat diagnostics or IO.
        let mut hasher = DefaultHasher::new();
        data.hash(&mut hasher);
        let hash = hasher.finish();
        let changed = REPORTED
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.clone(), hash)
            != Some(hash);
        if changed {
            for reason in &fixes {
                report(&format!("Settings repaired: {reason}"));
            }
            if let Err(error) = backup_repaired(&path, &data, &mut report) {
                report(&format!("Settings repair backup failed: {error}"));
            }
        }
        (s, LoadOutcome::Repaired(fixes))
    } else if migrated {
        (
            s,
            LoadOutcome::Migrated {
                from: version,
                to: SETTINGS_VERSION,
            },
        )
    } else {
        (s, LoadOutcome::Loaded)
    }
}

/// SemVer 2.0 syntax, bounded to the size allowed for the settings marker.
pub fn valid_seen_version(s: &str) -> bool {
    static PATTERN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    s.len() <= 32 && PATTERN.get_or_init(|| regex::Regex::new(
        r"\A(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-(0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*)(\.(0|[1-9][0-9]*|[0-9]*[A-Za-z-][0-9A-Za-z-]*))*)?(\+[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?\z"
    ).expect("valid semver regex")).is_match(s)
}

pub fn valid_theme(s: &str) -> bool {
    [
        "schiefer",
        "papier",
        "werkstatt",
        "weiss",
        "spaceship",
        "graphit",
        "silber",
        "komet",
        "creme",
        "mokka",
        "nebula",
    ]
    .contains(&s)
}

/// Genau `#rrggbb` (sechs Hexziffern, keine Kurzform, kein Alpha).
fn valid_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

// UTC calendar date; civil-from-days conversion avoids a new date dependency.
fn backup_date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days / 146_097;
    let day = days % 146_097;
    let year_of_era = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day_of_month = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!("{year:04}{month:02}{day_of_month:02}")
}

fn backup_repaired(path: &Path, data: &[u8], report: &mut impl FnMut(&str)) -> std::io::Result<()> {
    let stamp = backup_date(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    );
    backup_repaired_on_day(path, data, &stamp, report)
}

fn backup_repaired_on_day(
    path: &Path,
    data: &[u8],
    stamp: &str,
    report: &mut impl FnMut(&str),
) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    for number in 1..=9 {
        let suffix = if number == 1 {
            String::new()
        } else {
            format!("-{number}")
        };
        let target = path.with_file_name(format!("settings.json.bak-{stamp}{suffix}"));
        let mut file = match options.open(&target) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if fs::read(&target)? == data {
                    return Ok(());
                }
                report(&format!(
                    "Settings repair backup kept: {}",
                    target.display()
                ));
                continue;
            }
            Err(error) => return Err(error),
        };
        let result = file.write_all(data).and_then(|()| file.sync_all());
        if result.is_err() {
            let _ = fs::remove_file(target);
        }
        return result;
    }
    report("Settings repair backup limit reached");
    Ok(())
}

/// Kopie der unlesbaren Datei; vorhandene Sicherungen werden nie überschrieben.
fn backup(path: &Path) {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    for n in 0..1000u32 {
        let name = if n == 0 {
            format!("settings.json.broken-{stamp}")
        } else {
            format!("settings.json.broken-{stamp}-{n}")
        };
        let target = path.with_file_name(name);
        if target.exists() {
            continue;
        }
        let _ = fs::copy(path, target);
        return;
    }
}

/// Atomar speichern: Hilfsdatei (0600) im selben Ordner, fsync, rename.
/// Verweigert, wenn `settings` oder die vorhandene Datei eine neuere Version
/// haben als bekannt, außer `force_newer`.
pub fn save(dir: impl AsRef<Path>, settings: &Settings, force_newer: bool) -> Result<()> {
    let refuse =
        || Error::Unsupported("Einstellungen einer neueren Version werden nicht überschrieben");
    if settings.version > SETTINGS_VERSION && !force_newer {
        return Err(refuse());
    }
    if !force_newer {
        let on_disk = fs::read(dir.as_ref().join("settings.json"))
            .ok()
            .and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok())
            .and_then(|v| v.get("version").and_then(|v| v.as_u64()));
        if on_disk.is_some_and(|v| v > u64::from(SETTINGS_VERSION)) {
            return Err(refuse());
        }
    }
    fs::create_dir_all(dir.as_ref())
        .map_err(|e| from_io("Einstellungsordner anlegen", dir.as_ref(), e))?;
    let target = dir.as_ref().join("settings.json");
    let tmp = dir.as_ref().join(format!(
        ".settings-{}-{}.tmp",
        std::process::id(),
        TEMP.fetch_add(1, Ordering::Relaxed)
    ));
    let bytes = serde_json::to_vec_pretty(settings).map_err(|e| Error::Io {
        op: "Einstellungen serialisieren",
        path: target.clone(),
        source: std::io::Error::other(e),
    })?;
    use std::io::Write;
    let result = (|| {
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            // Von Anfang an 0600, kein Zeitfenster mit weiteren Rechten.
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts
            .open(&tmp)
            .map_err(|e| from_io("Hilfsdatei anlegen", &tmp, e))?;
        f.write_all(&bytes)
            .map_err(|e| from_io("Einstellungen schreiben", &tmp, e))?;
        f.sync_all()
            .map_err(|e| from_io("Einstellungen sichern", &tmp, e))?;
        fs::rename(&tmp, &target).map_err(|e| from_io("Einstellungen speichern", &target, e))?;
        if let Ok(d) = fs::File::open(dir.as_ref()) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    } else {
        REPORTED
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&target);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::ENV_LOCK;
    use std::ffi::OsString;

    fn write(dir: &Path, text: &str) {
        fs::write(dir.join("settings.json"), text).unwrap();
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n != "settings.json")
            .collect()
    }

    #[test]
    fn settings_v8_migrates_with_empty_sort_rules() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), r#"{"version":8}"#).unwrap();
        let (settings, outcome) = load(dir.path());
        assert!(matches!(outcome, LoadOutcome::Migrated { from: 8, to: 10 }));
        assert!(settings.sort.rules.is_empty());
    }

    #[test]
    fn external_tools_migrate_from_version_9_and_survive_a_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":9,"theme":"papier"}"#);
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Migrated { from: 9, to: 10 });
        assert!(settings.external_tools.is_empty() && settings.theme == "papier");
        settings.external_tools = vec![crate::external_tool::ExternalTool {
            id: "a".into(),
            name: "Vergleich".into(),
            program: "bcompare".into(),
            args: vec!["%fl".into(), "%fr".into()],
            shortcut: "F3".into(),
        }];
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()), (settings, LoadOutcome::Loaded));
        write(
            dir.path(),
            r#"{"version":10,"theme":"papier","external_tools":[{"id":"a"}]}"#,
        );
        let (settings, outcome) = load(dir.path());
        assert!(settings.external_tools.is_empty() && settings.theme == "papier");
        assert!(
            matches!(outcome, LoadOutcome::Repaired(ref f) if f.contains(&"external_tools".into()))
        );
    }

    #[test]
    fn toolbar_buttons_migrate_roundtrip_and_repair() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":9,"theme":"papier"}"#);
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Migrated { from: 9, to: 10 });
        assert!(settings.toolbar_buttons.is_empty());
        let button = |command: &str| ToolbarButton {
            command: command.into(),
            text: "Bauen".into(),
            icon: "tools".into(),
        };
        // Line breaks are legal in bookmark paths; unknown commands are kept.
        settings.toolbar_buttons = vec![button("bookmark:/tmp/a\nb"), button("tool:gone")];
        assert!(valid_toolbar_buttons(&settings.toolbar_buttons));
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()), (settings, LoadOutcome::Loaded));

        let good = json!({"command":"copy","text":"","icon":"copy"});
        let bad = |key: &str, value: serde_json::Value| {
            let mut item = good.clone();
            item[key] = value;
            item
        };
        for broken in [
            bad("command", json!("")),
            bad("command", json!("a\u{0}b")),
            bad("command", json!("ä".repeat(2101))),
            bad("text", json!("x".repeat(41))),
            bad("text", json!("a\nb")),
            bad("icon", json!("")),
            bad("icon", json!("../x")),
            bad("extra", json!(1)),
            json!(7),
        ] {
            write(
                dir.path(),
                &json!({"version":SETTINGS_VERSION,"toolbar_buttons":[broken,good.clone()]})
                    .to_string(),
            );
            let (settings, outcome) = load(dir.path());
            assert_eq!(settings.toolbar_buttons.len(), 1, "{broken}");
            assert_eq!(settings.toolbar_buttons[0].command, "copy");
            assert!(
                matches!(outcome, LoadOutcome::Repaired(ref f) if f.contains(&"toolbar_buttons".into()))
            );
        }
        for (value, kept) in [(json!(vec![good.clone(); 21]), 20), (json!({}), 0)] {
            write(
                dir.path(),
                &json!({"version":SETTINGS_VERSION,"toolbar_buttons":value}).to_string(),
            );
            let (settings, outcome) = load(dir.path());
            assert_eq!(settings.toolbar_buttons.len(), kept);
            assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        }
    }

    #[test]
    fn saved_filters_default_roundtrip_and_repairs() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":10}"#);
        let (settings, outcome) = load(dir.path());
        assert!(settings.saved_filters.is_empty());
        assert_eq!(outcome, LoadOutcome::Loaded);
        let good = json!({"id":"a", "name":"Pictures", "text":"photo", "chips":{"groups":["image","font","model3d","data","program"], "size":"small", "modified":"today", "extensions":["JPG"]}});
        let mut bad = good.clone();
        bad["id"] = json!("b");
        bad["chips"]["size"] = json!("huge");
        let mut whitespace = good.clone();
        whitespace["id"] = json!("c");
        whitespace["name"] = json!("  Pictures  ");
        write(
            dir.path(),
            &json!({"version":SETTINGS_VERSION,"saved_filters":[good.clone(), good.clone(), bad, whitespace, 7]})
                .to_string(),
        );
        let (settings, outcome) = load(dir.path());
        assert_eq!(settings.saved_filters.len(), 2);
        assert_eq!(settings.saved_filters[1].name, "Pictures");
        assert!(
            matches!(outcome, LoadOutcome::Repaired(ref f) if f.contains(&"saved_filters".into()))
        );
        assert!(valid_saved_filters(&settings.saved_filters));
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()).0.saved_filters, settings.saved_filters);
        for chips in [
            json!({"groups":["unknown"]}),
            json!({"groups":vec!["image";13]}),
            json!({"modified":"tomorrow"}),
            json!({"extensions":["a.b"]}),
            json!({"extensions":["abcdefghijklmnopq"]}),
            json!({"extensions":vec!["jpg";21]}),
            json!({"groups":null}),
            json!({"unknown":true}),
        ] {
            let mut invalid = good.clone();
            invalid["chips"] = chips;
            write(
                dir.path(),
                &json!({"version":SETTINGS_VERSION,"saved_filters":[invalid,good.clone()]})
                    .to_string(),
            );
            let (settings, outcome) = load(dir.path());
            assert_eq!(settings.saved_filters.len(), 1);
            assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        }
        for name in [String::new(), " ".into(), "x".repeat(61)] {
            let mut invalid = good.clone();
            invalid["name"] = json!(name);
            write(
                dir.path(),
                &json!({"version":SETTINGS_VERSION,"saved_filters":[invalid]}).to_string(),
            );
            assert!(load(dir.path()).0.saved_filters.is_empty());
        }
        let filters: Vec<_> = (0..51)
            .map(|id| {
                let mut f = good.clone();
                f["id"] = json!(id.to_string());
                f
            })
            .collect();
        write(
            dir.path(),
            &json!({"version":SETTINGS_VERSION,"saved_filters":filters}).to_string(),
        );
        let (settings, outcome) = load(dir.path());
        assert_eq!(settings.saved_filters.len(), 50);
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        for invalid in [json!(null), json!({}), json!(false)] {
            write(
                dir.path(),
                &json!({"version":SETTINGS_VERSION,"saved_filters":invalid}).to_string(),
            );
            let (settings, outcome) = load(dir.path());
            assert!(settings.saved_filters.is_empty());
            assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        }
    }

    #[test]
    fn automatic_accent_is_explicit_and_legacy_colors_stay_custom() {
        assert!(Settings::default().accent_automatic);
        let legacy: Settings = serde_json::from_str(r##"{"accent":"#4f8cff"}"##).unwrap();
        assert!(!legacy.accent_automatic);
        let fresh = Settings::default();
        let restored: Settings =
            serde_json::from_str(&serde_json::to_string(&fresh).unwrap()).unwrap();
        assert!(restored.accent_automatic);
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r##"{"version":7,"accent":"#4f8cff"}"##);
        assert!(!load(dir.path()).0.accent_automatic);
    }

    #[test]
    fn spring_loading_defaults_legacy_and_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = Settings::default();
        assert!(fresh.spring_load);
        assert_eq!(fresh.spring_load_delay_ms, 1250);
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert!(legacy.spring_load);
        assert_eq!(legacy.spring_load_delay_ms, 1250);
        write(dir.path(), r#"{"version":10}"#);
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert!(settings.spring_load);
        assert_eq!(settings.spring_load_delay_ms, 1250);
        settings.spring_load = false;
        settings.spring_load_delay_ms = 2000;
        save(dir.path(), &settings, false).unwrap();
        let (loaded, _) = load(dir.path());
        assert!(!loaded.spring_load);
        assert_eq!(loaded.spring_load_delay_ms, 2000);
    }

    #[test]
    fn spring_loading_repairs_invalid_values() {
        for (value, expected) in [
            ("-1", 500),
            ("499", 500),
            ("3001", 3000),
            ("1.5", 1250),
            ("null", 1250),
            (r#""bad""#, 1250),
        ] {
            let dir = tempfile::tempdir().unwrap();
            write(
                dir.path(),
                &format!(r#"{{"version":7,"spring_load_delay_ms":{value}}}"#),
            );
            let (settings, outcome) = load(dir.path());
            assert_eq!(settings.spring_load_delay_ms, expected);
            let LoadOutcome::Repaired(fixes) = outcome else {
                panic!("{value}");
            };
            assert!(fixes.contains(&"spring_load_delay_ms".to_owned()));
        }
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7,"spring_load":"false"}"#);
        let (settings, outcome) = load(dir.path());
        assert!(settings.spring_load);
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
    }

    #[test]
    fn starting_programs_asks_unless_it_was_switched_off() {
        let dir = tempfile::tempdir().unwrap();
        for (text, asks) in [
            (r#"{"version":10}"#, true),
            (r#"{"version":10,"confirm_run":"no"}"#, true),
            (r#"{"version":10,"confirm_run":null}"#, true),
            (r#"{"version":10,"confirm_run":false}"#, false),
        ] {
            write(dir.path(), text);
            assert_eq!(load(dir.path()).0.confirm_run, asks, "{text}");
        }
        assert!(serde_json::from_str::<Settings>("{}").unwrap().confirm_run);
        let settings = Settings {
            confirm_run: false,
            ..Settings::default()
        };
        save(dir.path(), &settings, false).unwrap();
        assert!(!load(dir.path()).0.confirm_run);
    }

    #[test]
    fn parent_entry_and_mount_banner_defaults_and_roundtrips_without_migration() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":10}"#);
        let (mut settings, outcome) = load(dir.path());
        assert!(settings.show_parent_entry);
        assert!(settings.show_mount_banner);
        assert_eq!(outcome, LoadOutcome::Loaded);
        let legacy: Settings = serde_json::from_str("{}").unwrap();
        assert!(legacy.show_parent_entry);
        assert!(legacy.show_mount_banner);
        settings.show_parent_entry = false;
        settings.show_mount_banner = false;
        save(dir.path(), &settings, false).unwrap();
        let (saved, _) = load(dir.path());
        assert!(!saved.show_parent_entry);
        assert!(!saved.show_mount_banner);
    }

    #[test]
    fn terminal_height_defaults_to_260_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7}"#);
        let (mut settings, _) = load(dir.path());
        assert_eq!(settings.terminal_height, 260);
        settings.terminal_height = 400;
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()).0.terminal_height, 400);
    }

    #[test]
    fn terminal_colors_default_to_green_roundtrip_and_repair() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7}"#);
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(settings.terminal_colors, "green");
        assert!(!matches!(outcome, LoadOutcome::Repaired(_)));
        settings.terminal_colors = "custom".into();
        settings.terminal_bg = "#112233".into();
        save(dir.path(), &settings, false).unwrap();
        let loaded = load(dir.path()).0;
        assert_eq!(
            (loaded.terminal_colors.as_str(), loaded.terminal_bg.as_str()),
            ("custom", "#112233")
        );
        write(
            dir.path(),
            r#"{"version":7,"terminal_colors":"pink","terminal_fg":"red"}"#,
        );
        let (bad, outcome) = load(dir.path());
        assert_eq!(
            (bad.terminal_colors.as_str(), bad.terminal_fg.as_str()),
            ("green", "#f0e6d2")
        );
        assert!(
            matches!(outcome, LoadOutcome::Repaired(ref f) if f.contains(&"terminal_colors".to_string()) && f.contains(&"terminal_fg".to_string()))
        );
    }

    #[test]
    fn terminal_shell_defaults_to_login_roundtrips_and_rejects_unknown() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7}"#);
        let (mut settings, _) = load(dir.path());
        assert_eq!(settings.terminal_shell, "login");
        settings.terminal_shell = "auto".into();
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()).0.terminal_shell, "auto");
        write(dir.path(), r#"{"version":7,"terminal_shell":"zsh"}"#);
        let (bad, outcome) = load(dir.path());
        assert_eq!(bad.terminal_shell, "login");
        assert!(
            matches!(outcome, LoadOutcome::Repaired(ref f) if f.contains(&"terminal_shell".to_string()))
        );
    }

    #[test]
    fn column_layout_migrates_triples_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version":7,"column_widths":{"normal":[90,100,150]}}"#,
        );
        let (mut s, _) = load(dir.path());
        assert_eq!(s.column_widths.normal, Some([90, 100, 150]));
        assert_eq!(s.owner_column_widths, ColumnWidths::default());
        assert!(s.column_order.is_empty());
        s.owner_column_widths.normal = Some([120, 80, 72]);
        s.owner_column_widths.ext = Some([100, 90, 80]);
        s.column_order.insert(
            "normal".into(),
            vec![
                "uid".into(),
                "size".into(),
                "type".into(),
                "modified".into(),
                "permissions".into(),
                "gid".into(),
            ],
        );
        save(dir.path(), &s, false).unwrap();
        assert_eq!(load(dir.path()).0, s);
    }

    #[test]
    fn exclusion_settings_default_migrate_roundtrip_and_repair() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7,"theme":"papier"}"#);
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(
            outcome,
            LoadOutcome::Migrated {
                from: 7,
                to: SETTINGS_VERSION
            }
        );
        assert_eq!(settings.theme, "papier");
        assert_eq!(settings.exclusions, Default::default());
        let good = serde_json::json!({
            "id": "test", "scope": "everywhere", "enabled": true, "note": "",
            "kind": {"glob": {"pattern": "[bad", "target": "both", "ignore_case": false}}
        });
        settings.exclusions.rules = vec![serde_json::from_value(good.clone()).unwrap()];
        settings.exclusions.use_gitignore = true;
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()), (settings.clone(), LoadOutcome::Loaded));

        let mut rules = vec![good.clone(), good.clone(), serde_json::json!(42)];
        let mut overlong = good.clone();
        overlong["id"] = serde_json::json!("too-long");
        overlong["kind"]["glob"]["pattern"] = serde_json::json!("x".repeat(257));
        rules.push(overlong);
        let mut relative = good.clone();
        relative["id"] = serde_json::json!("relative");
        relative["scope"] = serde_json::json!({"place": "relative"});
        rules.push(relative);
        for i in 1..151 {
            let mut rule = good.clone();
            rule["id"] = serde_json::json!(format!("test-{i}"));
            rules.push(rule);
        }
        let builtin = serde_json::json!([
            {"id":"unknown","enabled":false,"scope":"everywhere"},
            {"id":"builtin.git","enabled":false,"scope":{"place":"conn:p1!/data"}}
        ]);
        write(
            dir.path(),
            &serde_json::json!({
                "version":SETTINGS_VERSION,
                "exclusions": {"rules":rules,"builtin":builtin,"use_gitignore":true}
            })
            .to_string(),
        );
        let (loaded, outcome) = load(dir.path());
        assert!(matches!(outcome, LoadOutcome::Repaired(fixes) if fixes == ["exclusions"]));
        assert_eq!(loaded.exclusions.rules.len(), 150);
        assert!(loaded
            .exclusions
            .rules
            .iter()
            .all(|rule| matches!(&rule.kind,
            crate::exclude::RuleKind::Glob { pattern, .. } if pattern == "[bad")));
        assert_eq!(loaded.exclusions.builtin.len(), 1);
        assert!(loaded.exclusions.valid());
    }

    #[test]
    fn thumbnail_settings_default_migrate_roundtrip_and_repair() {
        let dir = tempfile::tempdir().unwrap();
        // A version-6 file without the thumbnail keys loads with the defaults and migrates.
        write(dir.path(), r#"{"version":6,"theme":"papier"}"#);
        let (mut s, outcome) = load(dir.path());
        assert_eq!(
            outcome,
            LoadOutcome::Migrated {
                from: 6,
                to: SETTINGS_VERSION
            }
        );
        assert_eq!(s.theme, "papier");
        assert_eq!(
            (
                s.thumb_size.as_str(),
                s.thumb_remember_view,
                s.thumb_max_file_mb,
                s.thumb_remote.as_str(),
                s.thumb_cache_limit_mb
            ),
            ("m", true, 256, "ask", 512)
        );
        s.thumb_size = "l".into();
        s.thumb_remember_view = false;
        s.thumb_max_file_mb = 1024;
        s.thumb_remote = "never".into();
        s.thumb_cache_limit_mb = 8192;
        save(dir.path(), &s, false).unwrap();
        let (again, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(again, s);
        // Invalid values fall back to the defaults and are reported.
        write(
            dir.path(),
            r#"{"version":7,"thumb_size":"xl","thumb_max_file_mb":100,"thumb_remote":"x","thumb_cache_limit_mb":130,"thumb_remember_view":"yes"}"#,
        );
        let (s, outcome) = load(dir.path());
        let LoadOutcome::Repaired(fixes) = outcome else {
            panic!("expected Repaired");
        };
        for key in [
            "thumb_size",
            "thumb_max_file_mb",
            "thumb_remote",
            "thumb_cache_limit_mb",
            "thumb_remember_view",
        ] {
            assert!(fixes.iter().any(|f| f == key), "{key}");
        }
        let d = Settings::default();
        assert_eq!(
            (
                s.thumb_size,
                s.thumb_max_file_mb,
                s.thumb_remote,
                s.thumb_cache_limit_mb
            ),
            (
                d.thumb_size,
                d.thumb_max_file_mb,
                d.thumb_remote,
                d.thumb_cache_limit_mb
            )
        );
        assert!(s.thumb_remember_view);
        for bad in [0u32, 64, 127, 129, 8193, 16384] {
            assert!(!valid_thumb_cache_limit(bad), "{bad}");
        }
        for good in [128u32, 512, 8192] {
            assert!(valid_thumb_cache_limit(good), "{good}");
        }
    }

    #[test]
    fn ownership_and_tint_defaults_roundtrip_and_repair() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7}"#);
        let (mut s, _) = load(dir.path());
        assert_eq!(s.pane_tint_strength, 100);
        assert!(!s.show_permissions_column);
        assert!(!s.show_uid_column);
        assert!(!s.show_gid_column);
        s.theme = "weiss".into();
        s.pane_tint_strength = 85;
        s.show_permissions_column = true;
        s.show_uid_column = true;
        s.show_gid_column = true;
        save(dir.path(), &s, false).unwrap();
        assert_eq!(load(dir.path()).0, s);
        for (raw, expected) in [
            ("-1", 80),
            ("79", 80),
            ("101", 100),
            ("999", 100),
            ("85.5", 100),
            ("null", 100),
        ] {
            write(
                dir.path(),
                &format!(r#"{{"version":7,"pane_tint_strength":{raw}}}"#),
            );
            let (s, result) = load(dir.path());
            assert_eq!(s.pane_tint_strength, expected);
            assert!(matches!(result, LoadOutcome::Repaired(_)));
        }
    }

    #[test]
    fn individual_owner_columns_migrate_and_roundtrip() {
        for (raw, expected) in [
            (r#"{"show_owner_columns":true}"#, [true, true, true]),
            (r#"{"show_owner_columns":false}"#, [false, false, false]),
            (
                r#"{"show_owner_columns":true,"show_permissions_column":false,"show_uid_column":true,"show_gid_column":false}"#,
                [false, true, false],
            ),
            (
                r#"{"show_owner_columns":true,"show_uid_column":false}"#,
                [true, false, true],
            ),
            (r#"{}"#, [false, false, false]),
        ] {
            let dir = tempfile::tempdir().unwrap();
            write(dir.path(), raw);
            let (s, _) = load(dir.path());
            assert_eq!(
                [
                    s.show_permissions_column,
                    s.show_uid_column,
                    s.show_gid_column
                ],
                expected
            );
            save(dir.path(), &s, false).unwrap();
            let stored = fs::read_to_string(dir.path().join("settings.json")).unwrap();
            assert!(!stored.contains("show_owner_columns"));
            assert_eq!(load(dir.path()).0, s);
        }
    }

    fn sample() -> Settings {
        let mut s = Settings {
            theme: "werkstatt".into(),
            accent: "#12abEF".into(),
            density: "compact".into(),
            font_size: 16,
            font_weight: "bold".into(),
            language: "en".into(),
            ..Settings::default()
        };
        s.bookmarks = vec![
            Bookmark {
                name: "Zeta".into(),
                path: "/z".into(),
                color: "#ff0000".into(),
                order: 2,
            },
            Bookmark {
                name: "Alpha".into(),
                path: "/a".into(),
                color: "#00ff00".into(),
                order: 0,
            },
            Bookmark {
                name: "Mitte".into(),
                path: "/m".into(),
                color: "#0000ff".into(),
                order: 1,
            },
        ];
        s.session.windows[1].tabs.push(Tab {
            path: "/tmp".into(),
            sort: "size".into(),
            filter: "*.rs".into(),
            lock_root: Some("/tmp".into()),
        });
        s.session.windows[1].active_tab = 1;
        s.session.active_window = 1;
        s
    }

    struct EnvRestore(Vec<(&'static str, Option<OsString>)>);
    impl EnvRestore {
        fn new(keys: &[&'static str]) -> Self {
            Self(keys.iter().map(|k| (*k, std::env::var_os(k))).collect())
        }
    }
    impl Drop for EnvRestore {
        fn drop(&mut self) {
            for (k, v) in &self.0 {
                match v {
                    Some(v) => std::env::set_var(k, v),
                    None => std::env::remove_var(k),
                }
            }
        }
    }

    #[test]
    fn right_button_defaults_repairs_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":10}"#);
        assert_eq!(load(dir.path()).0.right_button, RightButton::Menu);
        write(dir.path(), r#"{"version":10,"right_button":"unknown"}"#);
        let (mut settings, outcome) = load(dir.path());
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        assert_eq!(settings.right_button, RightButton::Menu);
        settings.right_button = RightButton::Mark;
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()).0.right_button, RightButton::Mark);
    }

    #[test]
    fn transfer_review_defaults_repairs_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":10}"#);
        assert_eq!(
            load(dir.path()).0.transfer_review,
            TransferReview::Conflicts
        );
        write(dir.path(), r#"{"version":10,"transfer_review":"unknown"}"#);
        let (mut settings, outcome) = load(dir.path());
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        assert_eq!(settings.transfer_review, TransferReview::Conflicts);
        for mode in [
            TransferReview::Always,
            TransferReview::Never,
            TransferReview::Conflicts,
        ] {
            settings.transfer_review = mode;
            save(dir.path(), &settings, false).unwrap();
            assert_eq!(load(dir.path()).0.transfer_review, mode);
        }
    }

    #[test]
    fn verify_policy_migration_validation_and_roundtrip() {
        use crate::ops::VerifyPolicy;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        fs::write(&file, r#"{"version":4}"#).unwrap();
        let (settings, outcome) = load(dir.path());
        assert_eq!(settings.verify_policy, VerifyPolicy::Auto);
        assert_eq!(
            outcome,
            LoadOutcome::Migrated {
                from: 4,
                to: SETTINGS_VERSION
            }
        );
        fs::write(&file, r#"{"version":7,"verify_policy":"bogus"}"#).unwrap();
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(settings.verify_policy, VerifyPolicy::Auto);
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        for policy in [
            VerifyPolicy::Never,
            VerifyPolicy::Auto,
            VerifyPolicy::Always,
        ] {
            settings.verify_policy = policy;
            save(dir.path(), &settings, false).unwrap();
            assert_eq!(load(dir.path()).0.verify_policy, policy);
        }
    }

    #[test]
    fn missing_file_gives_defaults_and_fresh() {
        let dir = tempfile::tempdir().unwrap();
        let (s, o) = load(dir.path());
        assert_eq!(s, Settings::default());
        assert_eq!(o, LoadOutcome::Fresh);
    }

    #[test]
    fn roundtrip_preserves_everything() {
        let dir = tempfile::tempdir().unwrap();
        let s = sample();
        save(dir.path(), &s, false).unwrap();
        let (back, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(back, s);
    }

    #[test]
    fn tab_locks_roundtrip_and_unlocked_tabs_omit_the_field() {
        let dir = tempfile::tempdir().unwrap();
        let s = sample();
        save(dir.path(), &s, false).unwrap();
        let data = fs::read(dir.path().join("settings.json")).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&data).unwrap();
        let tabs = &json["session"]["windows"][1]["tabs"];
        assert!(tabs[0].get("lockRoot").is_none());
        assert_eq!(tabs[1]["lockRoot"], "/tmp");
        assert_eq!(load(dir.path()), (s, LoadOutcome::Loaded));
    }

    #[test]
    fn archive_and_profile_tab_locks_roundtrip_without_repair() {
        let dir = tempfile::tempdir().unwrap();
        let mut settings = Settings::default();
        for (window, root) in settings
            .session
            .windows
            .iter_mut()
            .zip(["archive:/tmp/a.zip!/", "conn:p1!/home"])
        {
            let tab = &mut window.tabs[0];
            tab.path = root.into();
            tab.lock_root = Some(root.into());
        }
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()), (settings, LoadOutcome::Loaded));
    }

    #[test]
    fn invalid_tab_locks_keep_the_tabs() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version":10,"session":{"windows":[{"tabs":[
            {"path":"/a","lockRoot":""},{"path":"/b","lockRoot":"relative"},{"path":"/c","lockRoot":42},
            {"path":"/d","lockRoot":"/bad\u0000root"}
        ]}]}}"#,
        );
        let (s, outcome) = load(dir.path());
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        let tabs = &s.session.windows[0].tabs;
        assert_eq!(
            tabs.iter().map(|tab| tab.path.as_str()).collect::<Vec<_>>(),
            ["/a", "/b", "/c", "/d"]
        );
        assert!(tabs.iter().all(|t| t.lock_root.is_none()));
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r##"{"version":10,"theme":"papier","future_flag":{"a":1},
                "bookmarks":[{"name":"x","path":"/x","color":"#112233","order":0,"icon":"star"}],
                "session":{"windows":[{"tabs":[{"path":"/a","pinned":true}],"zoom":2}],"extra":1}}"##,
        );
        let (s, o) = load(dir.path());
        assert_eq!(o, LoadOutcome::Loaded);
        assert_eq!(s.theme, "papier");
        assert_eq!(s.bookmarks[0].name, "x");
        assert_eq!(s.session.windows[0].tabs[0].path, "/a");
        assert_eq!(s.session.windows[0].tabs[0].lock_root, None);
    }

    #[test]
    fn removed_mirror_setting_and_stale_keybinding_load_cleanly_and_are_dropped_on_save() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version":10,"mirror":true,"keybindings":{"mirror":"Ctrl+M","copy":"F9"}}"#,
        );
        let (s, o) = load(dir.path());
        assert_eq!(o, LoadOutcome::Loaded);
        assert!(leftovers(dir.path()).is_empty());
        // A binding for the removed command is just an unused map entry.
        assert_eq!(s.keybindings.get("copy").map(String::as_str), Some("F9"));
        save(dir.path(), &s, false).unwrap();
        let saved: serde_json::Value =
            serde_json::from_slice(&fs::read(dir.path().join("settings.json")).unwrap()).unwrap();
        assert!(saved.get("mirror").is_none(), "{saved}");
    }

    #[test]
    fn invalid_accent_is_replaced_and_reported() {
        for bad in [
            "red", "#fff", "#12345", "#1234567", "112233", "#gg0000", "#12345é", "",
        ] {
            let dir = tempfile::tempdir().unwrap();
            write(
                dir.path(),
                &format!(r#"{{"version":4,"accent":"{bad}","theme":"papier"}}"#),
            );
            let (s, o) = load(dir.path());
            assert_eq!(s.accent, Settings::default().accent, "accent {bad:?}");
            assert_eq!(s.theme, "papier", "valid fields survive");
            assert_eq!(o, LoadOutcome::Repaired(vec!["accent".into()]), "{bad:?}");
        }
        // Gültige Großschreibung bleibt unverändert.
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r##"{"version":10,"accent":"#AbCdEf"}"##);
        let (s, o) = load(dir.path());
        assert_eq!((s.accent.as_str(), o), ("#AbCdEf", LoadOutcome::Loaded));
    }

    #[test]
    fn accepts_new_themes() {
        for theme in ["graphit", "silber", "komet", "creme", "mokka", "nebula"] {
            assert!(valid_theme(theme));
        }
    }

    #[test]
    fn invalid_theme_is_replaced_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r##"{"version":4,"theme":"neon","accent":"#010203"}"##,
        );
        let (s, o) = load(dir.path());
        assert_eq!(s.theme, "schiefer");
        assert_eq!(s.accent, "#010203");
        assert_eq!(o, LoadOutcome::Repaired(vec!["theme".into()]));
    }

    #[test]
    fn spaceship_theme_is_accepted_and_survives_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r##"{"version":4,"theme":"spaceship"}"##);
        let (mut s, o) = load(dir.path());
        assert_eq!(s.theme, "spaceship");
        assert!(!matches!(o, LoadOutcome::Repaired(_)), "{o:?}");
        s.language = "en".into();
        save(dir.path(), &s, false).unwrap();
        let (again, o) = load(dir.path());
        assert_eq!(again.theme, "spaceship");
        assert!(!matches!(o, LoadOutcome::Repaired(_)), "{o:?}");
        assert_eq!(again, s);
    }

    #[test]
    fn wrong_typed_and_out_of_range_values_are_repaired() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version":4,"font_size":"huge","language":"fr","density":"tiny","font_weight":"heavy",
                "session":{"windows":[{"tabs":[],"active_tab":5}],"active_window":3}}"#,
        );
        let (s, o) = load(dir.path());
        let d = Settings::default();
        assert_eq!(s.font_size, d.font_size);
        assert_eq!(s.language, d.language);
        assert_eq!(s.density, d.density);
        assert_eq!(s.font_weight, "normal");
        assert_eq!(s.session.windows[0].tabs.len(), 1);
        assert_eq!(s.session.windows[0].active_tab, 0);
        assert_eq!(s.session.active_window, 0);
        let LoadOutcome::Repaired(fixes) = o else {
            panic!("expected Repaired");
        };
        assert!(fixes.iter().any(|f| f.starts_with("session:")));
        for k in ["font_size", "language", "density", "font_weight"] {
            assert!(fixes.iter().any(|f| f == k), "{k} missing in {fixes:?}");
        }
    }

    #[test]
    fn font_weight_defaults_for_old_files_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r#"{"version":7,"font_size":15}"#);
        let (s, o) = load(dir.path());
        assert_eq!(s.font_weight, "normal");
        assert!(!matches!(o, LoadOutcome::Repaired(_)), "{o:?}");
        let mut b = s.clone();
        b.font_weight = "bold".into();
        save(dir.path(), &b, false).unwrap();
        assert_eq!(load(dir.path()).0.font_weight, "bold");
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let dir = tempfile::tempdir().unwrap();
        let garbage = "{ this is not json";
        write(dir.path(), garbage);
        let (s, o) = load(dir.path());
        assert_eq!(s, Settings::default());
        assert_eq!(o, LoadOutcome::RecoveredFromCorrupt);
        let backups: Vec<_> = leftovers(dir.path());
        assert_eq!(backups.len(), 1, "{backups:?}");
        assert!(backups[0].starts_with("settings.json.broken-"));
        let stamp = backups[0].trim_start_matches("settings.json.broken-");
        assert!(stamp.chars().all(|c| c.is_ascii_digit() || c == '-'));
        assert_eq!(
            fs::read_to_string(dir.path().join(&backups[0])).unwrap(),
            garbage
        );
        // Zweiter Fehlerfall derselben Sekunde überschreibt die Sicherung nicht.
        let (_, o2) = load(dir.path());
        assert_eq!(o2, LoadOutcome::RecoveredFromCorrupt);
        assert_eq!(leftovers(dir.path()).len(), 2);
    }

    #[test]
    fn non_object_json_counts_as_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "[1,2,3]");
        let (s, o) = load(dir.path());
        assert_eq!(s, Settings::default());
        assert_eq!(o, LoadOutcome::RecoveredFromCorrupt);
        assert_eq!(leftovers(dir.path()).len(), 1);
    }

    #[test]
    fn config_dir_prefers_xdg_config_home() {
        let _guard = ENV_LOCK.lock().unwrap();
        let _restore = EnvRestore::new(&["XDG_CONFIG_HOME", "HOME"]);
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_var("XDG_CONFIG_HOME", tmp.path());
        std::env::set_var("HOME", "/nonexistent-home");
        assert_eq!(config_dir(), tmp.path().join("dualfile"));
        // Unbrauchbare Werte (leer, relativ) gelten als nicht gesetzt.
        std::env::set_var("XDG_CONFIG_HOME", "");
        assert_eq!(
            config_dir(),
            Path::new("/nonexistent-home/.config/dualfile")
        );
        std::env::set_var("XDG_CONFIG_HOME", "relative/dir");
        assert_eq!(
            config_dir(),
            Path::new("/nonexistent-home/.config/dualfile")
        );
    }

    #[test]
    fn config_dir_falls_back_to_home_dot_config() {
        let _guard = ENV_LOCK.lock().unwrap();
        let _restore = EnvRestore::new(&["XDG_CONFIG_HOME", "HOME"]);
        let tmp = tempfile::tempdir().unwrap();
        std::env::remove_var("XDG_CONFIG_HOME");
        std::env::set_var("HOME", tmp.path());
        let dir = config_dir();
        assert_eq!(dir, tmp.path().join(".config/dualfile"));
        // Und es lässt sich dort wirklich speichern und laden.
        save(&dir, &sample(), false).unwrap();
        assert!(dir.join("settings.json").is_file());
        assert_eq!(load(&dir).0, sample());
    }

    #[test]
    fn save_is_atomic_leaves_no_temp_file_and_uses_mode_0600() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("a/b");
        save(&nested, &sample(), false).unwrap();
        save(&nested, &Settings::default(), false).unwrap(); // Überschreiben
        let target = nested.join("settings.json");
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(leftovers(&nested).is_empty(), "{:?}", leftovers(&nested));
        assert_eq!(load(&nested).0, Settings::default());
        // Fehlschlag (Ziel ist ein Ordner) räumt die Hilfsdatei ebenfalls auf.
        let blocked = dir.path().join("blocked");
        fs::create_dir_all(blocked.join("settings.json")).unwrap();
        assert!(save(&blocked, &sample(), false).is_err());
        assert_eq!(leftovers(&blocked), Vec::<String>::new());
    }

    #[test]
    fn newer_version_is_reported_and_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let original = r#"{"version":99,"theme":"papier","novel":[1,2]}"#;
        write(dir.path(), original);
        let (s, o) = load(dir.path());
        assert_eq!(o, LoadOutcome::NewerVersion(99));
        assert_eq!(s.version, 99);
        // Weder mit dem geladenen Stand ...
        assert!(save(dir.path(), &s, false).is_err());
        // ... noch mit frisch erzeugten Standardwerten (Datei auf der Platte zählt).
        assert!(save(dir.path(), &Settings::default(), false).is_err());
        assert_eq!(
            fs::read_to_string(dir.path().join("settings.json")).unwrap(),
            original
        );
        assert!(leftovers(dir.path()).is_empty());
        // Ausdrücklich erzwungen geht es.
        save(dir.path(), &Settings::default(), true).unwrap();
        assert_eq!(load(dir.path()).1, LoadOutcome::Loaded);
    }

    #[test]
    fn migrates_v0_to_current() {
        let dir = tempfile::tempdir().unwrap();
        // v0: ohne `version`, Akzent als `accent_color`, Lesezeichen als Pfadliste.
        write(
            dir.path(),
            r##"{"theme":"papier","accent_color":"#aabbcc","bookmarks":["/home/u/Bilder","/mnt/media"]}"##,
        );
        let (s, o) = load(dir.path());
        assert_eq!(
            o,
            LoadOutcome::Migrated {
                from: 0,
                to: SETTINGS_VERSION
            }
        );
        assert_eq!(s.version, SETTINGS_VERSION);
        assert_eq!(s.theme, "papier");
        assert_eq!(s.accent, "#aabbcc");
        assert_eq!(s.bookmarks.len(), 2);
        assert_eq!(
            (
                s.bookmarks[0].name.as_str(),
                s.bookmarks[0].path.as_str(),
                s.bookmarks[0].order
            ),
            ("Bilder", "/home/u/Bilder", 0)
        );
        assert_eq!(
            (s.bookmarks[1].name.as_str(), s.bookmarks[1].order),
            ("media", 1)
        );
        // Gespeichert ist es danach v1 und lädt ohne Migration.
        save(dir.path(), &s, false).unwrap();
        let (again, o2) = load(dir.path());
        assert_eq!(o2, LoadOutcome::Loaded);
        assert_eq!(again, s);
        // Explizites version:0 migriert ebenso.
        write(dir.path(), r##"{"version":0,"accent_color":"#010101"}"##);
        let (s0, o0) = load(dir.path());
        assert_eq!(
            (s0.accent.as_str(), o0),
            (
                "#010101",
                LoadOutcome::Migrated {
                    from: 0,
                    to: SETTINGS_VERSION
                }
            )
        );
    }

    #[test]
    fn bookmark_order_is_preserved_through_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let s = sample();
        let names: Vec<_> = s.bookmarks.iter().map(|b| b.name.clone()).collect();
        let orders: Vec<_> = s.bookmarks.iter().map(|b| b.order).collect();
        save(dir.path(), &s, false).unwrap();
        let (back, _) = load(dir.path());
        assert_eq!(
            back.bookmarks
                .iter()
                .map(|b| b.name.clone())
                .collect::<Vec<_>>(),
            names
        );
        assert_eq!(
            back.bookmarks.iter().map(|b| b.order).collect::<Vec<_>>(),
            orders
        );
    }

    fn sample_profile(id: &str, name: &str) -> crate::connections::ConnectionProfile {
        crate::connections::ConnectionProfile {
            id: id.into(),
            name: name.into(),
            host: "ftp.example.org".into(),
            user: "u".into(),
            ..Default::default()
        }
    }

    #[test]
    fn version_1_files_without_connections_still_load() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r##"{"version":1,"theme":"papier","accent":"#010203","bookmarks":[{"name":"a","path":"/a","color":"#112233","order":0}]}"##,
        );
        let (s, o) = load(dir.path());
        assert_eq!(
            o,
            LoadOutcome::Migrated {
                from: 1,
                to: SETTINGS_VERSION
            }
        );
        assert_eq!(s.version, SETTINGS_VERSION);
        assert!(s.connections.is_empty() && s.plugins.is_empty());
        assert_eq!(s.theme, "papier");
        assert_eq!(s.bookmarks.len(), 1);
        // saving writes the new version and keeps loading
        save(dir.path(), &s, false).unwrap();
        let (again, o) = load(dir.path());
        assert_eq!(o, LoadOutcome::Loaded);
        assert_eq!(again, s);
    }

    #[test]
    fn connections_round_trip_and_hold_no_password() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sample();
        let mut p = sample_profile("p1", "Server");
        p.pins.push(crate::connections::PinEntry {
            protocol: crate::connections::PinProtocol::Ftps,
            host: "ftp.example.org".into(),
            port: 21,
            sha256: "ab".repeat(32),
            key_type: None,
        });
        s.connections = vec![p, sample_profile("p2", "Zweiter")];
        s.session.windows[0].tabs[0].path = "conn:p1!/home".into();
        save(dir.path(), &s, false).unwrap();
        let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
        // "kind": "password" names the login method; no field carries a password itself
        for field in ["\"password\":", "\"passphrase\":", "\"secret\":"] {
            assert!(!text.contains(field), "{field}");
        }
        let (back, o) = load(dir.path());
        assert_eq!(o, LoadOutcome::Loaded);
        assert_eq!(back, s);
        assert_eq!(back.session.windows[0].tabs[0].path, "conn:p1!/home");
    }

    #[test]
    fn unusable_profiles_are_dropped_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"version":2,"connections":[
                {"id":"p1","name":"Gut","host":"h","user":"u","port":21},
                {"id":"p2","name":"gut","host":"h","user":"u","port":21},
                {"id":"p1","name":"Andere","host":"h","user":"u","port":21},
                {"id":"p3","name":"Schlecht","host":"a b","user":"u","port":21},
                {"id":"p4","name":"Port","host":"h","user":"u","port":0},
                "kaputt",
                {"id":"p5","name":"Fünf","host":"h","user":"u","port":22,"protocol":"sftp","tls":"none"}
            ]}"#,
        );
        let (s, o) = load(dir.path());
        let ids: Vec<&str> = s.connections.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["p1", "p5"]);
        assert_eq!(o, LoadOutcome::Repaired(vec!["connections".into()]));
        // a connections value of the wrong type is replaced as a whole
        write(dir.path(), r#"{"version":2,"connections":{"a":1}}"#);
        let (s, o) = load(dir.path());
        assert!(s.connections.is_empty());
        assert_eq!(o, LoadOutcome::Repaired(vec!["connections".into()]));
    }

    #[test]
    fn at_most_the_limit_of_profiles_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let list: Vec<serde_json::Value> = (0..110)
            .map(|i| {
                serde_json::json!({"id": format!("p{i}"), "name": format!("n{i}"),
                    "host": "h", "user": "u", "port": 21})
            })
            .collect();
        write(
            dir.path(),
            &serde_json::json!({"version": 2, "connections": list}).to_string(),
        );
        let (s, _) = load(dir.path());
        assert_eq!(s.connections.len(), crate::connections::MAX_CONNECTIONS);
    }

    fn plugin(id: &str) -> PluginEntry {
        PluginEntry {
            id: id.into(),
            manifest_sha256: "cd".repeat(32),
            enabled: true,
            ..PluginEntry::default()
        }
    }

    #[test]
    fn version_2_files_load_with_an_empty_plugin_list() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), r##"{"version":2,"theme":"papier"}"##);
        let (s, o) = load(dir.path());
        assert_eq!(
            o,
            LoadOutcome::Migrated {
                from: 2,
                to: SETTINGS_VERSION
            }
        );
        assert!(s.plugins.is_empty());
        save(dir.path(), &s, false).unwrap();
        assert_eq!(load(dir.path()).1, LoadOutcome::Loaded);
    }

    #[test]
    fn plugins_round_trip_and_defaults_grant_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = sample();
        let mut granted = plugin("beispiel");
        granted.write_granted = true;
        granted.failures = 2;
        granted.disabled_reason = Some(crate::plugins::DisableReason::Failures);
        s.plugins = vec![granted, plugin("zweites")];
        save(dir.path(), &s, false).unwrap();
        let (back, o) = load(dir.path());
        assert_eq!(o, LoadOutcome::Loaded);
        assert_eq!(back, s);
        // an entry with only id and hash grants nothing
        write(
            dir.path(),
            &format!(
                r#"{{"version":4,"plugins":[{{"id":"a","manifest_sha256":"{}"}}]}}"#,
                "ab".repeat(32)
            ),
        );
        let (s, _) = load(dir.path());
        let entry = &s.plugins[0];
        assert!(!entry.enabled && !entry.unsandboxed && !entry.write_granted);
    }

    #[test]
    fn unusable_plugin_entries_are_dropped_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "ab".repeat(32);
        write(
            dir.path(),
            &format!(
                r#"{{"version":4,"plugins":[
                {{"id":"gut","manifest_sha256":"{hash}"}},
                {{"id":"gut","manifest_sha256":"{hash}"}},
                {{"id":"BAD/ID","manifest_sha256":"{hash}"}},
                {{"id":"hash","manifest_sha256":"nope"}},
                "kaputt",
                {{"id":"zwei","manifest_sha256":"{hash}","enabled":true}}
            ]}}"#
            ),
        );
        let (s, o) = load(dir.path());
        let ids: Vec<&str> = s.plugins.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["gut", "zwei"]);
        assert_eq!(o, LoadOutcome::Repaired(vec!["plugins".into()]));
        write(dir.path(), r#"{"version":4,"plugins":{"a":1}}"#);
        let (s, o) = load(dir.path());
        assert!(s.plugins.is_empty());
        assert_eq!(o, LoadOutcome::Repaired(vec!["plugins".into()]));
    }

    #[test]
    fn at_most_the_limit_of_plugins_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let hash = "ab".repeat(32);
        let list: Vec<serde_json::Value> = (0..60)
            .map(|i| serde_json::json!({"id": format!("p{i}"), "manifest_sha256": hash}))
            .collect();
        write(
            dir.path(),
            &serde_json::json!({"version": 3, "plugins": list}).to_string(),
        );
        let (s, _) = load(dir.path());
        assert_eq!(s.plugins.len(), MAX_PLUGINS);
    }
}

#[cfg(test)]
mod ssh_migration_tests {
    use super::*;
    use crate::connections::{ConnectionProtocol, ConnectionTls, SshTransport};

    #[test]
    fn version_three_profiles_keep_builtin_and_version_four_inherits_ssh_values() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"{"version":3,"connections":[{"id":"p1","name":"old","protocol":"sftp","tls":"none","host":"nas","user":"u","port":22}]}"#;
        fs::write(dir.path().join("settings.json"), old).unwrap();
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(
            outcome,
            LoadOutcome::Migrated {
                from: 3,
                to: SETTINGS_VERSION
            }
        );
        assert_eq!(settings.connections[0].transport, SshTransport::Builtin);
        let p = &mut settings.connections[0];
        p.transport = SshTransport::Openssh;
        p.protocol = ConnectionProtocol::Sftp;
        p.tls = ConnectionTls::None;
        p.port = 0;
        p.user.clear();
        assert!(p.validate().is_ok());
        save(dir.path(), &settings, false).unwrap();
        let (back, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(back, settings);
        let mut invalid = back.connections[0].clone();
        invalid.save_secret = true;
        assert!(invalid.validate().is_err());
        invalid.save_secret = false;
        invalid.host = "-oProxyCommand=x".into();
        assert!(invalid.validate().is_err());
    }
}

#[cfg(test)]
mod updater_migration_tests {
    use super::*;
    #[test]
    fn legacy_defaults_and_new_settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), r#"{"version":7}"#).unwrap();
        let (mut s, _) = load(dir.path());
        assert!(s.check_updates_on_start);
        assert!(!s.tray_enabled && !s.start_menu_prompted);
        assert_eq!(s.start_menu_prompt_count, 0);
        assert!(!s.autostart_prompted);
        assert!(s.dismissed_update_version.is_empty() && s.last_update_check.is_none());
        s.check_updates_on_start = false;
        s.tray_enabled = true;
        s.start_menu_prompted = true;
        s.start_menu_prompt_count = 3;
        s.autostart_prompted = true;
        s.dismissed_update_version = "1.2.3".into();
        s.last_update_check = Some("2026-01-01T00:00:00Z".into());
        save(dir.path(), &s, false).unwrap();
        assert_eq!(load(dir.path()).0, s);
    }
}

#[cfg(test)]
mod release_notes_tests {
    use super::*;

    #[test]
    fn missing_marker_loads_without_repair_and_marker_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        value.as_object_mut().unwrap().remove("last_seen_version");
        fs::write(dir.path().join("settings.json"), value.to_string()).unwrap();
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(settings.last_seen_version, None);
        settings.last_seen_version = Some("0.3.5-rc.1+build.2".into());
        save(dir.path(), &settings, false).unwrap();
        assert_eq!(load(dir.path()), (settings, LoadOutcome::Loaded));
    }

    #[test]
    fn invalid_marker_is_repaired_and_semver_is_bounded() {
        for invalid in [
            "01.2.3",
            "1.2",
            "1.2.3-01",
            "1.2.3\n",
            "",
            "1.2.3+abcdefghijklmnopqrstuvwxyz123",
        ] {
            assert!(!valid_seen_version(invalid), "{invalid}");
            let dir = tempfile::tempdir().unwrap();
            let mut value = serde_json::to_value(Settings::default()).unwrap();
            value["last_seen_version"] = serde_json::json!(invalid);
            fs::write(dir.path().join("settings.json"), value.to_string()).unwrap();
            let (settings, outcome) = load(dir.path());
            assert_eq!(settings.last_seen_version, None);
            assert_eq!(
                outcome,
                LoadOutcome::Repaired(vec!["last_seen_version".into()])
            );
        }
        for valid in ["0.3.10", "0.3.5-rc.1", "1.2.3+build.01", "1.2.3-0.a-1"] {
            assert!(valid_seen_version(valid), "{valid}");
        }
    }
}

pub const SIDEBAR_SECTIONS: &[&str] = &["places", "remote", "devices", "network", "filters"];
pub fn valid_sidebar_key(key: &str) -> bool {
    key.len() <= 4112
        && !key.chars().any(char::is_control)
        && key.split_once(':').is_some_and(|(kind, value)| {
            !value.is_empty()
                && [
                    "xdg", "bookmark", "drive", "fstab", "conn", "mount", "trash", "net", "system",
                ]
                .contains(&kind)
        })
}
#[cfg(test)]
mod sidebar_tests {
    use super::*;
    #[test]
    fn discovery_is_opt_in_and_round_trips_without_migration() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!Settings::default().sidebar_discovery);
        fs::write(dir.path().join("settings.json"), r#"{"version":10}"#).unwrap();
        let (mut settings, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert!(!settings.sidebar_discovery);
        settings.sidebar_discovery = true;
        save(dir.path(), &settings, false).unwrap();
        assert!(load(dir.path()).0.sidebar_discovery);
        fs::write(
            dir.path().join("settings.json"),
            r#"{"version":7,"sidebar_discovery":"yes"}"#,
        )
        .unwrap();
        let (settings, outcome) = load(dir.path());
        assert!(!settings.sidebar_discovery);
        assert_eq!(
            outcome,
            LoadOutcome::Repaired(vec!["sidebar_discovery".into()])
        );
    }
    #[test]
    fn old_files_default_silently_and_bad_fields_repair() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), r#"{"version":10}"#).unwrap();
        let (s, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(s.sidebar_mode, "full");
        assert_eq!(s.sidebar_width, 210);
        fs::write(dir.path().join("settings.json"), r#"{"version":7,"sidebar_mode":7,"sidebar_width":999,"sidebar_collapsed":["bad"],"sidebar_hidden":["bad"]}"#).unwrap();
        let (s, outcome) = load(dir.path());
        assert_eq!(s.sidebar_width, 400);
        assert!(s.sidebar_hidden.is_empty());
        let LoadOutcome::Repaired(fixes) = outcome else {
            panic!()
        };
        for key in [
            "sidebar_mode",
            "sidebar_width",
            "sidebar_collapsed",
            "sidebar_hidden",
        ] {
            assert!(fixes.contains(&key.to_owned()));
        }
        fs::write(
            dir.path().join("settings.json"),
            serde_json::to_vec(
                &serde_json::json!({"version":7,"sidebar_hidden":vec!["drive:/x";501]}),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(load(dir.path()).0.sidebar_hidden.len(), 500);
    }
    #[test]
    fn title_bar_migrates_repairs_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"version":8,"tray_enabled":true}"#).unwrap();
        let (s, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Migrated { from: 8, to: 10 });
        assert_eq!(s.title_bar, "auto");
        assert!(s.tray_enabled);
        fs::write(&path, r#"{"version":10,"tray_enabled":true}"#).unwrap();
        let (mut s, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(s.title_bar, "auto");
        assert!(s.tray_enabled);
        for mode in TITLE_BARS {
            s.title_bar = mode.into();
            save(dir.path(), &s, false).unwrap();
            assert_eq!(load(dir.path()).0.title_bar, mode);
        }
        for value in [r#""invalid""#, "3"] {
            fs::write(&path, format!(r#"{{"version":10,"title_bar":{value}}}"#)).unwrap();
            let (s, outcome) = load(dir.path());
            assert_eq!(s.title_bar, "auto");
            assert!(
                matches!(outcome, LoadOutcome::Repaired(keys) if keys.contains(&"title_bar".to_owned()))
            );
        }
    }

    #[test]
    fn settings_window_size_defaults_and_repairs() {
        let dir = tempfile::tempdir().unwrap();
        // An older file without the fields loads silently with the defaults.
        fs::write(dir.path().join("settings.json"), r#"{"version":10}"#).unwrap();
        let (s, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(s.settings_window_size_mode, "ask");
        assert_eq!(s.settings_window_size, WindowSize::default());
        // A valid remembered size and mode round-trip.
        fs::write(
            dir.path().join("settings.json"),
            r#"{"version":10,"settings_window_size_mode":"always","settings_window_size":{"width":900,"height":700}}"#,
        )
        .unwrap();
        let (s, outcome) = load(dir.path());
        assert_eq!(outcome, LoadOutcome::Loaded);
        assert_eq!(s.settings_window_size_mode, "always");
        assert_eq!(
            s.settings_window_size,
            WindowSize {
                width: 900,
                height: 700
            }
        );
        // Unknown mode, a size below the minimum or only one dimension are repaired.
        for (text, key) in [
            (
                r#"{"version":7,"settings_window_size_mode":"sometimes"}"#,
                "settings_window_size_mode",
            ),
            (
                r#"{"version":7,"settings_window_size_mode":3}"#,
                "settings_window_size_mode",
            ),
            (
                r#"{"version":7,"settings_window_size":{"width":100,"height":100}}"#,
                "settings_window_size",
            ),
            (
                r#"{"version":7,"settings_window_size":{"width":900}}"#,
                "settings_window_size",
            ),
            (
                r#"{"version":7,"settings_window_size":"900x700"}"#,
                "settings_window_size",
            ),
            (
                r#"{"version":7,"settings_window_size":{"width":900,"height":700,"x":1}}"#,
                "settings_window_size",
            ),
            (
                r#"{"version":7,"settings_window_size":{"width":99999,"height":700}}"#,
                "settings_window_size",
            ),
        ] {
            fs::write(dir.path().join("settings.json"), text).unwrap();
            let (s, outcome) = load(dir.path());
            assert_eq!(s.settings_window_size_mode, "ask", "{text}");
            assert_eq!(s.settings_window_size, WindowSize::default(), "{text}");
            let LoadOutcome::Repaired(fixes) = outcome else {
                panic!("{text}")
            };
            assert!(fixes.contains(&key.to_owned()), "{text}");
        }
    }
    #[test]
    fn settings_window_size_validator() {
        let size = |width, height| WindowSize { width, height };
        assert!(size(0, 0).is_valid());
        assert!(size(520, 420).is_valid());
        assert!(size(16384, 16384).is_valid());
        assert!(!size(519, 420).is_valid());
        assert!(!size(520, 419).is_valid());
        assert!(!size(0, 500).is_valid());
        assert!(!size(600, 0).is_valid());
        assert!(!size(16385, 600).is_valid());
    }
}

#[cfg(test)]
mod repair_tests {
    use super::*;

    #[test]
    fn session_repairs_explain_original_counts_in_messages_and_log() {
        for (session, expected) in [
            (
                serde_json::json!({"windows": [], "active_window": 0}),
                "no windows (windows=0)",
            ),
            (
                serde_json::json!({"windows": [{"tabs": [], "active_tab": 0}]}),
                "window 0 has no tabs (tabs=0)",
            ),
            (
                serde_json::json!({"windows": [{"tabs": [{}], "active_tab": 9}]}),
                "window 0 active_tab=9 outside tabs (tabs=1)",
            ),
            (
                serde_json::json!({"windows": [{"tabs": [{}]}], "active_window": 7}),
                "active_window=7 outside windows (windows=1)",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let data = serde_json::to_vec(
                &serde_json::json!({"version": SETTINGS_VERSION, "session": session}),
            )
            .unwrap();
            fs::write(dir.path().join("settings.json"), &data).unwrap();
            let mut logged = Vec::new();
            let (settings, outcome) =
                load_with_diagnostics(dir.path(), |m| logged.push(m.to_owned()));
            let LoadOutcome::Repaired(messages) = outcome else {
                panic!("expected repair")
            };
            assert_eq!(
                messages
                    .iter()
                    .filter(|m| m.starts_with("session:"))
                    .count(),
                1,
                "{messages:?}"
            );
            assert!(
                messages.iter().any(|m| m.contains(expected)),
                "{messages:?}"
            );
            assert!(logged.iter().any(|m| m.contains(expected)), "{logged:?}");
            assert!(!settings.session.windows.is_empty());
            assert_eq!(settings.session.active_window, 0);
            for window in settings.session.windows {
                assert!(window.active_tab < window.tabs.len());
            }
        }
    }

    fn repair_backups(dir: &Path) -> Vec<PathBuf> {
        let mut paths: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| {
                p.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("settings.json.bak-")
            })
            .collect();
        paths.sort();
        paths
    }

    #[test]
    fn repeated_content_reports_and_attempts_backup_once_but_keeps_banner() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let original = br#"{"version":7,"font_size":999}"#;
        fs::write(&path, original).unwrap();
        let mut logged = Vec::new();
        let (_, first) = load_with_diagnostics(dir.path(), |m| logged.push(m.to_owned()));
        assert!(matches!(first, LoadOutcome::Repaired(_)));
        assert_eq!(logged, ["Settings repaired: font_size"]);
        let backups = repair_backups(dir.path());
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).unwrap(), original);
        fs::remove_file(&backups[0]).unwrap();
        logged.clear();
        for _ in 0..3 {
            let (_, repeated) = load_with_diagnostics(dir.path(), |m| logged.push(m.to_owned()));
            assert_eq!(repeated, first);
        }
        assert!(logged.is_empty());
        assert!(repair_backups(dir.path()).is_empty());
    }

    #[test]
    fn changed_content_reports_all_reasons_and_preserves_both_contents() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let original = br#"{"version":7,"font_size":999,"theme":"invalid"}"#;
        let changed = br#"{"version":7,"font_size":998,"theme":"invalid"}"#;
        fs::write(&path, original).unwrap();
        load(dir.path());
        let first = repair_backups(dir.path()).pop().unwrap();
        fs::write(&path, changed).unwrap();
        let mut logged = Vec::new();
        load_with_diagnostics(dir.path(), |m| logged.push(m.to_owned()));
        assert!(logged.iter().any(|m| m == "Settings repaired: font_size"));
        assert!(logged.iter().any(|m| m == "Settings repaired: theme"));
        assert_eq!(fs::read(&first).unwrap(), original);
        let backups = repair_backups(dir.path());
        assert_eq!(backups.len(), 2);
        let second = backups.iter().find(|p| **p != first).unwrap();
        assert_eq!(fs::read(second).unwrap(), changed);
        // A midnight between loads may start a new day's unsuffixed backup.
        if second.to_string_lossy().ends_with("-2") {
            assert!(logged
                .iter()
                .any(|m| m.starts_with("Settings repair backup kept:")));
        }
    }

    #[test]
    fn successful_save_resets_reported_content() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let original = br#"{"version":7,"font_size":999}"#;
        fs::write(&path, original).unwrap();
        let (settings, _) = load(dir.path());
        save(dir.path(), &settings, false).unwrap();
        // Removing the backup proves a new attempt as well as a new log.
        for backup in repair_backups(dir.path()) {
            fs::remove_file(backup).unwrap();
        }
        fs::write(&path, original).unwrap();
        let mut logged = Vec::new();
        load_with_diagnostics(dir.path(), |m| logged.push(m.to_owned()));
        assert_eq!(logged, ["Settings repaired: font_size"]);
        let backups = repair_backups(dir.path());
        assert_eq!(backups.len(), 1);
        assert_eq!(fs::read(&backups[0]).unwrap(), original);
    }

    #[test]
    fn same_day_backups_keep_originals_and_stop_at_nine() {
        assert_eq!(backup_date(0), "19700101");
        assert_eq!(backup_date(1_709_164_800), "20240229");
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut logged = Vec::new();
        for number in 1..=9 {
            backup_repaired_on_day(&path, &[number], "20240229", &mut |m| {
                logged.push(m.to_owned())
            })
            .unwrap();
        }
        let backups = repair_backups(dir.path());
        assert_eq!(backups.len(), 9);
        for (index, backup) in backups.iter().enumerate() {
            assert_eq!(fs::read(backup).unwrap(), [index as u8 + 1]);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(backup).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
        }
        assert!(backups[1].ends_with("settings.json.bak-20240229-2"));
        assert!(logged
            .iter()
            .all(|m| m.starts_with("Settings repair backup kept:")));
        logged.clear();
        backup_repaired_on_day(&path, &[1], "20240229", &mut |m| logged.push(m.to_owned()))
            .unwrap();
        assert!(logged.is_empty());
        backup_repaired_on_day(&path, &[10], "20240229", &mut |m| logged.push(m.to_owned()))
            .unwrap();
        assert_eq!(
            logged.last().unwrap(),
            "Settings repair backup limit reached"
        );
        assert_eq!(repair_backups(dir.path()), backups);
        for (index, backup) in backups.iter().enumerate() {
            assert_eq!(fs::read(backup).unwrap(), [index as u8 + 1]);
        }
    }

    #[test]
    fn backup_fails_when_target_is_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let data = br#"{"version":7,"session":{"windows":[]}}"#;
        fs::create_dir(dir.path().join("settings.json.bak-20240229")).unwrap();
        let mut logged = Vec::new();
        let result =
            backup_repaired_on_day(&path, data, "20240229", &mut |m| logged.push(m.to_owned()));
        assert!(result.is_err());
    }

    #[test]
    fn load_repairs_an_empty_session_despite_backup_failure() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, br#"{"version":7,"session":{"windows":[]}}"#).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        // Cover a UTC midnight between preparing the targets and loading settings.
        for seconds in [now, now + 86_400] {
            fs::create_dir(
                dir.path()
                    .join(format!("settings.json.bak-{}", backup_date(seconds))),
            )
            .unwrap();
        }
        let mut logged = Vec::new();
        let (settings, outcome) = load_with_diagnostics(dir.path(), |m| logged.push(m.to_owned()));
        assert!(path.is_file());
        assert!(
            logged
                .iter()
                .any(|m| m.starts_with("Settings repair backup failed:")),
            "{logged:?}"
        );
        assert!(matches!(outcome, LoadOutcome::Repaired(_)));
        assert!(!settings.session.windows.is_empty());
        assert_eq!(settings.session.active_window, 0);
        for window in settings.session.windows {
            assert!(window.active_tab < window.tabs.len());
        }
    }
}
