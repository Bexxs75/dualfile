//! Input validation for every command. The UI is not trusted: paths must be absolute,
//! normalized and free of NUL bytes and `..`; names go through the core's name check.

use crate::convert::{SettingsDto, UiError};
use dualfile_core::archive::MSG_READ_ONLY;
use dualfile_core::connections::{parse_profile_path, PROFILE_PATH_PREFIX};
use dualfile_core::names::validate_name;
use dualfile_core::vfs::{parse_ipc_path, Scheme, VPath};
use std::path::{Component, Path, PathBuf};

/// Start of every serialized archive location (local paths start with `/`).
const ARCHIVE_PREFIX: &str = "archive:";
/// Starts of serialized server locations (`ftp:<connection id>!<path>`).
const REMOTE_PREFIXES: [&str; 5] = ["ftp:", "sftp:", "smb:", "nfs:", "webdav:"];
/// Start of a serialized plugin location (`plugin:<plugin id>!<path>`).
const PLUGIN_PREFIX: &str = "plugin:";

/// Shown when something would be written to a plugin location where only local folders are
/// allowed, or when trash is asked for there.
pub const MSG_NO_PLUGIN_TRASH: &str =
    "Ein Plugin-Ort hat keinen Papierkorb; dort hilft nur „Endgültig löschen“";
pub const MSG_NO_PLUGIN_TARGET: &str =
    "Hier wird nur in lokale Ordner geschrieben, nicht an einen Plugin-Ort";

/// Shown when trash is asked for on a server (which has none; deleting for good needs the
/// delete plan and its confirmation).
pub const MSG_NO_REMOTE_TRASH: &str =
    "Auf einem Server gibt es keinen Papierkorb; dort hilft nur „Endgültig löschen“";
/// Shown when something would be written to a server where only local folders are allowed
/// (the synchronisation targets).
pub const MSG_NO_REMOTE_SYNC_TARGET: &str =
    "Abgleichen schreibt nur in lokale Ordner, nicht auf einen Server";

/// Linux `PATH_MAX`.
pub const MAX_PATH_BYTES: usize = 4096;
/// Upper bound for one operation's item list.
pub const MAX_ITEMS: usize = 100_000;
/// Folders the UI may ask to watch at once (two windows, a little headroom).
pub const MAX_WATCHED: usize = 8;

fn invalid_path(message: &str) -> UiError {
    UiError::new("invalidPath", message)
}

/// Parses a path from the UI: a local path, an archive location in the IPC format
/// (`archive:<outer>!<inner>`) or a server location (`ftp:<connection id>!<path>`,
/// `sftp:…`; whether the connection exists is the router's question). For local paths `~` and
/// `~/…` expand to the home folder; the result is absolute and normalized (no `.`, no
/// doubled or trailing slashes). `..` is rejected.
pub fn parse_path(raw: &str, home: &Path) -> Result<VPath, UiError> {
    if raw.contains('\0') {
        return Err(invalid_path("Der Pfad enthält ein ungültiges Zeichen"));
    }
    if raw.is_empty() {
        return Err(invalid_path("Der Pfad ist leer"));
    }
    if raw.len() > MAX_PATH_BYTES {
        return Err(invalid_path("Der Pfad ist zu lang"));
    }
    if raw.starts_with(ARCHIVE_PREFIX) {
        // `archive:<outer>!<inner>`: the core parser checks nesting depth, encoding, `..`
        // and the outer location; nothing is expanded or normalized here.
        return Ok(parse_ipc_path(raw)?);
    }
    if raw.starts_with(PLUGIN_PREFIX) {
        // Checked strictly (a forged one is an invalid path); whether the plugin is switched
        // on is the router's question (`disconnected` otherwise).
        return Ok(parse_ipc_path(raw)?);
    }
    if REMOTE_PREFIXES.iter().any(|prefix| raw.starts_with(prefix)) {
        // forged ones (bad id, `..`, control characters, relative) fail as invalid paths
        return Ok(parse_ipc_path(raw)?);
    }
    let expanded: PathBuf = if raw == "~" {
        home.to_path_buf()
    } else if let Some(rest) = raw.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(raw)
    };
    if expanded.as_os_str().len() > MAX_PATH_BYTES {
        return Err(invalid_path("Der Pfad ist zu lang"));
    }
    if !expanded.is_absolute() {
        return Err(invalid_path("Der Pfad ist nicht absolut"));
    }
    if expanded
        .components()
        .any(|part| matches!(part, Component::ParentDir))
    {
        return Err(invalid_path("Der Pfad darf kein „..“ enthalten"));
    }
    let normalized: PathBuf = expanded.components().collect();
    Ok(VPath::local(normalized)?)
}

/// The scan API never resolves archive, connection or plugin locations.
pub fn scan_path(raw: &str, home: &Path) -> Result<PathBuf, UiError> {
    if [
        "archive:", "ftp:", "sftp:", "smb:", "nfs:", "webdav:", "conn:", "plugin:",
    ]
    .iter()
    .any(|prefix| raw.starts_with(prefix))
    {
        return Err(UiError::new("invalidInput", "Nur lokale Ordner"));
    }
    let path = parse_path(raw, home)?;
    if path.scheme() != Scheme::Local {
        return Err(UiError::new("invalidInput", "Nur lokale Ordner"));
    }
    Ok(path.path().to_path_buf())
}

#[cfg(test)]
pub fn parse_paths(raw: &[String], home: &Path) -> Result<Vec<VPath>, UiError> {
    parse_paths_with(raw, |path| parse_path(path, home))
}

/// A list of paths (not empty, at most `MAX_ITEMS`), each parsed by `parse`.
pub fn parse_paths_with(
    raw: &[String],
    mut parse: impl FnMut(&str) -> Result<VPath, UiError>,
) -> Result<Vec<VPath>, UiError> {
    if raw.is_empty() {
        return Err(invalid_path("Keine Einträge angegeben"));
    }
    if raw.len() > MAX_ITEMS {
        return Err(invalid_path("Zu viele Einträge"));
    }
    raw.iter().map(|path| parse(path)).collect()
}

/// Operations on the file system root itself make no sense and are refused.
pub fn reject_root(path: &VPath) -> Result<(), UiError> {
    if path.path().parent().is_none() {
        return Err(invalid_path("Die Wurzel kann nicht verändert werden"));
    }
    Ok(())
}

pub fn reject_roots(paths: &[VPath]) -> Result<(), UiError> {
    paths.iter().try_for_each(reject_root)
}

/// Archives are read-only: every command that changes a location refuses archive paths with
/// the kind `readOnly` (the core refuses them, too; this gives the answer before a job
/// is even queued).
pub fn reject_archive_writes(paths: &[VPath]) -> Result<(), UiError> {
    if paths.iter().any(|path| path.scheme() == Scheme::Archive) {
        return Err(UiError::new("readOnly", MSG_READ_ONLY));
    }
    Ok(())
}

/// Server locations are refused (`unsupported`, with `message`) by commands that cannot work
/// there.
pub fn reject_remote(paths: &[VPath], message: &'static str) -> Result<(), UiError> {
    if let Some(path) = paths.iter().find(|path| path.scheme().is_remote()) {
        let message = if path.scheme() == Scheme::Plugin {
            if message == MSG_NO_REMOTE_TRASH {
                MSG_NO_PLUGIN_TRASH
            } else {
                MSG_NO_PLUGIN_TARGET
            }
        } else {
            message
        };
        return Err(UiError::new("unsupported", message));
    }
    Ok(())
}

pub fn check_name(name: &str) -> Result<(), UiError> {
    Ok(validate_name(name)?)
}

fn valid_color(color: &str) -> bool {
    color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn bad_settings(what: &str) -> UiError {
    UiError::new(
        "invalidSettings",
        format!("Ungültige Einstellungen: {what}"),
    )
}

fn plain_text(text: &str, max_bytes: usize) -> bool {
    text.len() <= max_bytes && !text.contains('\0')
}

/// A path the settings may keep: local, in an archive, or the persistent server form
/// `conn:<profile id>!<path>`. The location of a running connection (`ftp:<id>!…`) would be
/// stale at the next start and is refused.
fn settings_path(text: &str) -> bool {
    if !plain_text(text, MAX_PATH_BYTES) {
        return false;
    }
    if REMOTE_PREFIXES
        .iter()
        .any(|prefix| text.starts_with(prefix))
        || text.starts_with(PLUGIN_PREFIX)
    {
        return false;
    }
    if text.starts_with(PROFILE_PATH_PREFIX) {
        return parse_profile_path(text).is_ok();
    }
    true
}

/// Checks settings coming from the UI before they are written (the core only repairs on load).
pub fn validate_settings(s: &SettingsDto) -> Result<(), UiError> {
    if !dualfile_core::exclude::ExclusionSettings::from(s.exclusions.clone()).valid() {
        return Err(bad_settings("exclusions"));
    }
    if !s.sort.valid() {
        return Err(bad_settings("sort"));
    }
    if !dualfile_core::settings::valid_saved_filters(&s.saved_filters) {
        return Err(bad_settings("saved_filters"));
    }
    if !dualfile_core::external_tool::valid_tools(&s.external_tools) {
        return Err(bad_settings("external_tools"));
    }
    if !dualfile_core::settings::valid_toolbar_buttons(&s.toolbar_buttons) {
        return Err(bad_settings("toolbar_buttons"));
    }
    if !["hidden", "icons", "full"].contains(&s.sidebar_mode.as_str())
        || !(160..=400).contains(&s.sidebar_width)
        || s.sidebar_collapsed.len() > 8
        || s.sidebar_collapsed
            .iter()
            .any(|v| !dualfile_core::settings::SIDEBAR_SECTIONS.contains(&v.as_str()))
        || s.sidebar_hidden.len() > 500
        || s.sidebar_hidden
            .iter()
            .any(|v| !dualfile_core::settings::valid_sidebar_key(v))
    {
        return Err(bad_settings("sidebar"));
    }
    if !dualfile_core::settings::TITLE_BARS.contains(&s.title_bar.as_str()) {
        return Err(bad_settings("title_bar"));
    }
    if !dualfile_core::settings::SETTINGS_WINDOW_SIZE_MODES
        .contains(&s.settings_window_size_mode.as_str())
        || !s.settings_window_size.is_valid()
    {
        return Err(bad_settings("settings_window_size"));
    }
    if s.last_seen_version
        .as_deref()
        .is_some_and(|v| !dualfile_core::settings::valid_seen_version(v))
    {
        return Err(bad_settings("last_seen_version"));
    }
    if !["schiefer", "papier", "werkstatt", "weiss", "spaceship"].contains(&s.theme.as_str()) {
        return Err(bad_settings("Theme"));
    }
    if !["compact", "normal", "comfortable"].contains(&s.density.as_str()) {
        return Err(bad_settings("Dichte"));
    }
    if !["de", "en", "auto"].contains(&s.language.as_str()) {
        return Err(bad_settings("Sprache"));
    }
    if !dualfile_core::settings::THUMB_SIZES.contains(&s.thumb_size.as_str())
        || !dualfile_core::settings::THUMB_MAX_FILE_MB.contains(&s.thumb_max_file_mb)
        || !dualfile_core::settings::THUMB_REMOTE_MODES.contains(&s.thumb_remote.as_str())
        || !dualfile_core::settings::valid_thumb_cache_limit(s.thumb_cache_limit_mb)
    {
        return Err(bad_settings("Miniaturen"));
    }
    if !(500..=3000).contains(&s.spring_load_delay_ms) {
        return Err(bad_settings("Spring-Loading"));
    }
    if !["auto", "bash", "login"].contains(&s.terminal_shell.as_str()) {
        return Err(bad_settings("Terminal-Shell"));
    }
    if !["theme", "classic", "green", "amber", "light", "custom"]
        .contains(&s.terminal_colors.as_str())
    {
        return Err(bad_settings("Terminal-Farben"));
    }
    if !valid_color(&s.terminal_bg) || !valid_color(&s.terminal_fg) {
        return Err(bad_settings("Terminal-Farbe"));
    }
    if !valid_color(&s.accent) {
        return Err(bad_settings("Akzentfarbe"));
    }
    if !(8..=32).contains(&s.font_size) {
        return Err(bad_settings("Schriftgröße"));
    }
    if !["normal", "bold"].contains(&s.font_weight.as_str()) {
        return Err(bad_settings("Schriftstärke"));
    }
    if s.bookmarks.len() > 200 {
        return Err(bad_settings("zu viele Lesezeichen"));
    }
    for bookmark in &s.bookmarks {
        if !plain_text(&bookmark.name, 255)
            || !settings_path(&bookmark.path)
            || !valid_color(&bookmark.color)
        {
            return Err(bad_settings("Lesezeichen"));
        }
    }
    if !(80..=100).contains(&s.pane_tint_strength) {
        return Err(bad_settings("pane_tint_strength"));
    }
    for c in [&s.pane_color_left, &s.pane_color_right] {
        if !c.is_empty() && !valid_color(c) {
            return Err(bad_settings("Fensterfarbe"));
        }
    }
    if s.keybindings.len() > 200 {
        return Err(bad_settings("zu viele Tastenkürzel"));
    }
    for (command, spec) in &s.keybindings {
        if !plain_text(command, 64) || !plain_text(spec, 64) {
            return Err(bad_settings("Tastenkürzel"));
        }
    }
    let windows = &s.session.windows;
    if windows.len() > 8 || (!windows.is_empty() && s.session.active_window >= windows.len()) {
        return Err(bad_settings("Fenster"));
    }
    for window in windows {
        if window.tabs.len() > 200
            || (!window.tabs.is_empty() && window.active_tab >= window.tabs.len())
        {
            return Err(bad_settings("Reiter"));
        }
        for tab in &window.tabs {
            if !settings_path(&tab.path)
                || tab.lock_root.as_deref().is_some_and(|root| {
                    root.len() > MAX_PATH_BYTES || !dualfile_core::settings::valid_lock_root(root)
                })
                || !plain_text(&tab.sort, 64)
                || !plain_text(&tab.filter, 1024)
            {
                return Err(bad_settings("Reiter"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::convert::{BookmarkDto, SessionDto, TabDto, WindowSessionDto};

    const HOME: &str = "/home/demo";

    fn parse(raw: &str) -> Result<PathBuf, UiError> {
        parse_path(raw, Path::new(HOME)).map(|v| v.path().to_path_buf())
    }

    #[test]
    fn verify_policy_is_validated_on_deserialization() {
        let mut value = serde_json::to_value(settings()).unwrap();
        for policy in ["never", "auto", "always"] {
            value["verifyPolicy"] = serde_json::json!(policy);
            let dto: SettingsDto = serde_json::from_value(value.clone()).unwrap();
            assert!(validate_settings(&dto).is_ok());
        }
        value["verifyPolicy"] = serde_json::json!("invalid");
        assert!(serde_json::from_value::<SettingsDto>(value).is_err());
    }

    #[test]
    fn accepts_and_normalizes_absolute_paths() {
        assert_eq!(parse("/a//b/./c/").unwrap(), PathBuf::from("/a/b/c"));
        assert_eq!(parse("/").unwrap(), PathBuf::from("/"));
    }

    #[test]
    fn expands_the_home_shortcut_only_at_the_start() {
        assert_eq!(parse("~").unwrap(), PathBuf::from(HOME));
        assert_eq!(parse("~/Doku").unwrap(), PathBuf::from("/home/demo/Doku"));
        assert!(parse("~user").is_err());
        assert!(parse("/a/~").is_ok());
    }

    #[test]
    fn rejects_relative_empty_nul_parent_and_overlong_paths() {
        for bad in ["", "a/b", "./a", "/a/../b", "/..", "/a\0b", "~/../x"] {
            let error = parse(bad).unwrap_err();
            assert_eq!(error.kind, "invalidPath", "{bad:?}");
        }
        let long = format!("/{}", "x".repeat(MAX_PATH_BYTES));
        assert!(parse(&long).is_err());
    }

    #[test]
    fn nul_error_message_does_not_echo_the_path() {
        let error = parse("/secret\0x").unwrap_err();
        assert!(!error.message.contains("secret"));
    }

    #[test]
    fn server_locations_are_parsed_strictly() {
        let home = Path::new(HOME);
        let ok = parse_path("ftp:abc!/x", home).unwrap();
        assert_eq!(ok.scheme(), Scheme::Ftp);
        assert_eq!(ok.conn_id(), Some("abc"));
        assert_eq!(ok.path(), Path::new("/x"));
        assert_eq!(
            parse_path("sftp:abc!/", home).unwrap().scheme(),
            Scheme::Sftp
        );
        // the path after the first `!` is taken literally
        let odd = parse_path("ftp:a!/we!rd%21", home).unwrap();
        assert_eq!(odd.path(), Path::new("/we!rd%21"));
        assert_eq!(dualfile_core::format_ipc_path(&odd), "ftp:a!/we!rd%21");
        // doubled slashes are normalized like everywhere
        assert_eq!(
            parse_path("ftp:a!//x///y/", home).unwrap().path(),
            Path::new("/x/y")
        );
        // forged ones fail as invalid paths
        for raw in [
            "ftp:ABC!/x",
            "ftp:a!/../x",
            "ftp:a",
            "sftp:a!/a\nb",
            "ftp:a!relative",
            "ftp:!/x",
            "ftp:a b!/x",
            "sftp:a!/a\\b",
        ] {
            assert_eq!(
                parse_path(raw, home).unwrap_err().kind,
                "invalidPath",
                "{raw}"
            );
        }
        let long = format!("ftp:a!/{}", "x".repeat(MAX_PATH_BYTES));
        assert_eq!(parse_path(&long, home).unwrap_err().kind, "invalidPath");
        // a list may mix places; each entry is parsed on its own
        let list = parse_paths(&["/a".into(), "ftp:abc!/x".into()], home).unwrap();
        assert_eq!(list[1].scheme(), Scheme::Ftp);
        // a local path that merely looks similar is still local
        assert_eq!(parse("/ftp:abc!/x").unwrap(), PathBuf::from("/ftp:abc!/x"));
        assert!(parse_path("ftp:", home).is_err());
    }

    #[test]
    fn plugin_locations_parse_strictly_and_never_end_up_in_the_settings() {
        let home = Path::new(HOME);
        for raw in ["plugin:example!/x", "plugin:a-1!/", "plugin:a!/we!rd"] {
            let path = parse_path(raw, home).unwrap();
            assert_eq!(path.scheme(), Scheme::Plugin, "{raw}");
        }
        assert!(!settings_path("plugin:a!/x"));
        // forged ones are invalid paths, not "unsupported"
        for raw in [
            "plugin:",
            "plugin:A!/x",
            "plugin:a!/../x",
            "plugin:a!x",
            "plugin:a b!/x",
        ] {
            assert_eq!(
                parse_path(raw, home).unwrap_err().kind,
                "invalidPath",
                "{raw}"
            );
        }
        // a list may mix places; a forged plugin entry refuses the whole list
        let list = parse_paths(&["/a".into(), "plugin:p!/x".into()], home).unwrap();
        assert_eq!(list[1].scheme(), Scheme::Plugin);
        assert!(parse_paths(&["/a".into(), "plugin:P!/x".into()], home).is_err());
        // a local path that only looks similar is still local
        assert_eq!(
            parse("/plugin:p!/x").unwrap(),
            PathBuf::from("/plugin:p!/x")
        );
        // plugin locations count as remote for the commands that cannot work there
        let plugin = VPath::plugin("p", "/a").unwrap();
        assert!(reject_remote(&[plugin], MSG_NO_REMOTE_TRASH).is_err());
    }

    #[test]
    fn remote_writes_are_refused_with_the_given_message() {
        let local = VPath::local("/a").unwrap();
        let remote = VPath::ftp("c1", "/a").unwrap();
        assert!(reject_remote(std::slice::from_ref(&local), MSG_NO_REMOTE_TRASH).is_ok());
        let error = reject_remote(&[local, remote], MSG_NO_REMOTE_TRASH).unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert_eq!(error.message, MSG_NO_REMOTE_TRASH);
    }

    #[test]
    fn path_lists_must_not_be_empty_or_huge() {
        assert!(parse_paths(&[], Path::new(HOME)).is_err());
        let ok = parse_paths(&["/a".into(), "~/b".into()], Path::new(HOME)).unwrap();
        assert_eq!(ok.len(), 2);
        assert!(parse_paths(&["/a".into(), "x".into()], Path::new(HOME)).is_err());
        let many = vec!["/a".to_owned(); MAX_ITEMS + 1];
        assert!(parse_paths(&many, Path::new(HOME)).is_err());
    }

    #[test]
    fn the_root_is_refused_for_changing_operations() {
        assert!(reject_root(&VPath::local("/").unwrap()).is_err());
        assert!(reject_root(&VPath::local("/a").unwrap()).is_ok());
        assert!(reject_roots(&[VPath::local("/a").unwrap(), VPath::local("/").unwrap()]).is_err());
    }

    #[test]
    fn archive_paths_use_the_ipc_format_and_keep_exclamation_and_percent_marks() {
        let home = Path::new(HOME);
        let plain = parse_path("archive:/home/u/a.zip!/dir/x.txt", home).unwrap();
        assert_eq!(plain.scheme(), Scheme::Archive);
        assert_eq!(plain.path(), Path::new("/dir/x.txt"));
        assert_eq!(plain.outer().unwrap().path(), Path::new("/home/u/a.zip"));
        let odd = parse_path("archive:/home/u/a%21b%25c.zip!/x", home).unwrap();
        assert_eq!(odd.outer().unwrap().path(), Path::new("/home/u/a!b%c.zip"));
        assert_eq!(
            dualfile_core::format_ipc_path(&odd),
            "archive:/home/u/a%21b%25c.zip!/x"
        );
        let nested = parse_path("archive:archive:/a.zip%21/in.tar!/x", home).unwrap();
        assert_eq!(nested.archive_depth(), 2);
        // local paths are not confused with archive paths and still get normalized
        assert_eq!(parse("/archive:/x").unwrap(), PathBuf::from("/archive:/x"));
    }

    #[test]
    fn forged_archive_paths_are_refused() {
        for bad in [
            "archive:/x.zip!/../../etc/passwd",
            "archive:/x.zip!/a/../b",
            "archive:relative.zip!/x",
            "archive:/x.zip",
            "archive:/x.zip!relative",
            "archive:/x.zip!/a\0b",
            "archive:/a%zz.zip!/x",
            "archive:~/x.zip!/x",
            "archive:archive:archive:archive:/a.zip%2521!/b!/c!/d!/e",
        ] {
            assert!(parse_path(bad, Path::new(HOME)).is_err(), "{bad:?}");
        }
        let long = format!("archive:/x.zip!/{}", "a".repeat(MAX_PATH_BYTES));
        assert_eq!(
            parse_path(&long, Path::new(HOME)).unwrap_err().kind,
            "invalidPath"
        );
    }

    #[test]
    fn writes_to_archive_paths_are_refused_as_read_only() {
        let local = VPath::local("/a").unwrap();
        let inside = parse_path("archive:/a.zip!/x", Path::new(HOME)).unwrap();
        assert!(reject_archive_writes(std::slice::from_ref(&local)).is_ok());
        let error = reject_archive_writes(&[local, inside]).unwrap_err();
        assert_eq!(error.kind, "readOnly");
        assert_eq!(error.message, MSG_READ_ONLY);
    }

    #[test]
    fn names_use_the_core_rules() {
        for bad in ["", ".", "..", "a/b", "a\0b"] {
            assert_eq!(check_name(bad).unwrap_err().kind, "invalidName", "{bad:?}");
        }
        assert!(check_name("ok name.txt").is_ok());
    }

    #[test]
    fn spaceship_theme_validates_and_unknown_theme_is_rejected() {
        let mut s = settings();
        s.theme = "spaceship".into();
        validate_settings(&s).unwrap();
        let core = dualfile_core::settings::Settings::from(&s);
        assert_eq!(SettingsDto::from(&core).theme, "spaceship");
        s.theme = "neon".into();
        assert!(validate_settings(&s).is_err());
    }

    #[test]
    fn white_and_owner_settings_validate_and_roundtrip() {
        let mut s = settings();
        s.theme = "weiss".into();
        s.show_permissions_column = true;
        s.show_uid_column = true;
        s.show_gid_column = true;
        for strength in [80, 85, 100] {
            s.pane_tint_strength = strength;
            validate_settings(&s).unwrap();
            let core = dualfile_core::settings::Settings::from(&s);
            let dto = SettingsDto::from(&core);
            assert_eq!(dto.pane_tint_strength, strength);
            assert!(dto.show_permissions_column);
            assert!(dto.show_uid_column);
            assert!(dto.show_gid_column);
        }
        for strength in [0, 79, 101, 255] {
            s.pane_tint_strength = strength;
            assert!(validate_settings(&s).is_err());
        }
        let mut old = serde_json::to_value(settings()).unwrap();
        old.as_object_mut().unwrap().remove("paneTintStrength");
        old.as_object_mut().unwrap().remove("showPermissionsColumn");
        old.as_object_mut().unwrap().remove("showUidColumn");
        old.as_object_mut().unwrap().remove("showGidColumn");
        let dto: SettingsDto = serde_json::from_value(old).unwrap();
        assert_eq!(dto.pane_tint_strength, 100);
        assert!(!dto.show_permissions_column);
        assert!(!dto.show_uid_column);
        assert!(!dto.show_gid_column);
    }

    #[test]
    fn thumbnail_settings_are_validated_and_roundtrip() {
        let mut s = settings();
        validate_settings(&s).unwrap();
        s.thumb_size = "l".into();
        s.thumb_remember_view = false;
        s.thumb_max_file_mb = 1024;
        s.thumb_remote = "always".into();
        s.thumb_cache_limit_mb = 8192;
        validate_settings(&s).unwrap();
        let core = dualfile_core::settings::Settings::from(&s);
        assert_eq!(SettingsDto::from(&core), s);
        for change in [
            |s: &mut SettingsDto| s.thumb_size = "xl".into(),
            |s: &mut SettingsDto| s.thumb_max_file_mb = 100,
            |s: &mut SettingsDto| s.thumb_remote = "maybe".into(),
            |s: &mut SettingsDto| s.thumb_cache_limit_mb = 100,
            |s: &mut SettingsDto| s.thumb_cache_limit_mb = 200,
            |s: &mut SettingsDto| s.thumb_cache_limit_mb = 9000,
        ] {
            let mut bad = settings();
            change(&mut bad);
            assert!(validate_settings(&bad).is_err());
        }
    }

    #[test]
    fn exclusion_limits_allow_syntax_errors_and_reject_bad_places() {
        let mut settings = SettingsDto::from(&dualfile_core::settings::Settings::default());
        let rule = |scope: serde_json::Value, pattern: String| {
            serde_json::from_value(serde_json::json!({
                "id":"pattern", "scope":scope, "enabled":true, "note":"",
                "kind":{"glob":{"pattern":pattern,"target":"both","ignoreCase":false}}
            }))
            .unwrap()
        };
        for place in ["/media/demo", "conn:p1!/data", "conn:unknown!/data"] {
            settings.exclusions.rules =
                vec![rule(serde_json::json!({"place":place}), "[unclosed".into())];
            assert!(validate_settings(&settings).is_ok(), "{place}");
        }
        for place in [
            "relative",
            "archive:/a.zip!/x",
            "sftp:id!/data",
            &format!("/{}", "x".repeat(512)),
        ] {
            settings.exclusions.rules = vec![rule(serde_json::json!({"place":place}), "*".into())];
            assert_eq!(
                validate_settings(&settings).unwrap_err().kind,
                "invalidSettings",
                "{place}"
            );
        }
        settings.exclusions.rules = vec![rule(serde_json::json!("everywhere"), "x".repeat(257))];
        assert_eq!(
            validate_settings(&settings).unwrap_err().kind,
            "invalidSettings"
        );
    }

    #[test]
    fn saved_filters_validate_at_the_ipc_boundary() {
        let mut s = settings();
        let filter = dualfile_core::settings::SavedFilter {
            id: "a".into(),
            name: "Pictures".into(),
            text: "".into(),
            chips: Default::default(),
        };
        s.saved_filters = vec![filter.clone()];
        assert!(validate_settings(&s).is_ok());
        s.saved_filters.push(filter);
        assert!(validate_settings(&s).is_err());
        s.saved_filters.pop();
        s.saved_filters[0].chips.size = Some("huge".into());
        assert!(validate_settings(&s).is_err());
    }

    #[test]
    fn toolbar_buttons_validate_at_the_ipc_boundary() {
        let mut s = settings();
        let button = dualfile_core::settings::ToolbarButton {
            command: "bookmark:/a\nb".into(),
            text: String::new(),
            icon: "pin".into(),
        };
        s.toolbar_buttons = vec![button.clone(); 20];
        assert!(validate_settings(&s).is_ok());
        s.toolbar_buttons.push(button);
        assert!(validate_settings(&s).is_err());
        s.toolbar_buttons.truncate(1);
        s.toolbar_buttons[0].command = "a\0".into();
        assert!(validate_settings(&s).is_err());
    }

    fn settings() -> SettingsDto {
        SettingsDto {
            exclusions: Default::default(),
            saved_filters: vec![],
            external_tools: vec![],
            toolbar_buttons: vec![],
            sort: Default::default(),
            sidebar_mode: "full".into(),
            sidebar_width: 210,
            sidebar_collapsed: vec![],
            sidebar_hidden: vec![],
            sidebar_discovery: false,
            settings_window_size_mode: "ask".into(),
            settings_window_size: Default::default(),
            version: 1,
            transfer_review: Default::default(),
            verify_policy: Default::default(),
            theme: "schiefer".into(),
            accent: "#4f8cff".into(),
            accent_automatic: false,
            show_parent_entry: true,
            show_mount_banner: true,
            confirm_run: true,
            right_button: Default::default(),
            spring_load: true,
            spring_load_delay_ms: 1250,
            thumb_size: "m".into(),
            thumb_remember_view: true,
            thumb_max_file_mb: 256,
            thumb_remote: "ask".into(),
            thumb_cache_limit_mb: 512,
            terminal_height: 260,
            terminal_shell: "auto".into(),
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
            density: "normal".into(),
            font_size: 13,
            font_weight: "normal".into(),
            language: "auto".into(),
            bookmarks: vec![BookmarkDto {
                name: "x".into(),
                path: "/x".into(),
                color: "#112233".into(),
                order: 0,
            }],
            extension_column: false,
            show_permissions_column: false,
            show_uid_column: false,
            show_gid_column: false,
            pane_tint_strength: 100,
            pane_color_left: String::new(),
            pane_color_right: String::new(),
            keybindings: Default::default(),
            column_widths: Default::default(),
            owner_column_widths: Default::default(),
            column_order: Default::default(),
            session: SessionDto {
                windows: vec![WindowSessionDto {
                    tabs: vec![TabDto {
                        path: "/x".into(),
                        sort: "name".into(),
                        filter: String::new(),
                        lock_root: None,
                    }],
                    active_tab: 0,
                }],
                active_window: 0,
            },
        }
    }

    #[test]
    fn release_note_marker_validates_and_survives_dto_roundtrip() {
        let mut dto = settings();
        dto.last_seen_version = Some("0.3.5-rc.1+build.2".into());
        assert!(validate_settings(&dto).is_ok());
        let core = dualfile_core::settings::Settings::from(&dto);
        assert_eq!(
            SettingsDto::from(&core).last_seen_version,
            dto.last_seen_version
        );
        for invalid in [
            "01.2.3",
            "0.3.5-01",
            "0.3.5\n",
            "1.2.3+abcdefghijklmnopqrstuvwxyz123",
        ] {
            dto.last_seen_version = Some(invalid.into());
            assert!(validate_settings(&dto).is_err());
        }
        let mut json = serde_json::to_value(settings()).unwrap();
        json.as_object_mut().unwrap().remove("lastSeenVersion");
        let legacy: SettingsDto = serde_json::from_value(json).unwrap();
        assert_eq!(legacy.last_seen_version, None);
    }

    #[test]
    fn valid_settings_pass_and_bad_values_fail() {
        assert!(validate_settings(&settings()).is_ok());
        let mut s = settings();
        s.theme = "neon".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.accent = "red".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.terminal_colors = "pink".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.terminal_bg = "#12345".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.terminal_fg = "#12345g".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        for preset in ["theme", "classic", "green", "amber", "light", "custom"] {
            s.terminal_colors = preset.into();
            assert!(validate_settings(&s).is_ok(), "{preset}");
        }
        let mut s = settings();
        s.font_size = 80;
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.font_weight = "bold".into();
        assert!(validate_settings(&s).is_ok());
        s.font_weight = "heavy".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.bookmarks[0].path = "/a\0b".into();
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.session.windows[0].active_tab = 3;
        assert!(validate_settings(&s).is_err());
        let mut s = settings();
        s.session.active_window = 5;
        assert_eq!(validate_settings(&s).unwrap_err().kind, "invalidSettings");
    }
}

#[cfg(test)]
mod scan_tests {
    use super::*;
    #[test]
    fn local_only_with_fixed_error_and_existing_path_validation() {
        for path in [
            "archive:/tmp/a.zip!/",
            "ftp:id!/",
            "sftp:id!/",
            "smb:id!/",
            "webdav:id!/",
            "conn:id!/",
            "plugin:id!/",
        ] {
            assert_eq!(
                scan_path(path, Path::new("/home/demo")).unwrap_err(),
                UiError::new("invalidInput", "Nur lokale Ordner")
            );
        }
        assert_eq!(
            scan_path("~/data", Path::new("/home/demo")).unwrap(),
            PathBuf::from("/home/demo/data")
        );
        assert!(scan_path("/tmp/../secret", Path::new("/home/demo")).is_err());
    }
}

#[cfg(test)]
mod smb_tests {
    use super::{parse_path, scan_path};
    use dualfile_core::vfs::Scheme;
    use std::path::Path;
    #[test]
    fn smb_paths_are_remote_and_traversal_is_rejected() {
        let home = Path::new("/home/demo");
        assert_eq!(
            parse_path("smb:id!/folder", home).unwrap().scheme(),
            Scheme::Smb
        );
        assert!(parse_path("smb:id!/../folder", home).is_err());
    }

    #[test]
    fn webdav_paths_are_remote_and_traversal_is_rejected() {
        let home = Path::new("/home/demo");
        assert_eq!(
            parse_path("webdav:id!/folder", home).unwrap().scheme(),
            Scheme::Webdav
        );
        assert!(parse_path("webdav:id!/../folder", home).is_err());
    }

    #[test]
    fn nfs_paths_are_remote_and_traversal_is_rejected() {
        let home = Path::new("/home/demo");
        assert_eq!(
            parse_path("nfs:id!/folder", home).unwrap().scheme(),
            Scheme::Nfs
        );
        assert!(parse_path("nfs:id!/../folder", home).is_err());
        assert!(scan_path("nfs:id!/folder", home).is_err());
        assert!(scan_path("webdav:id!/folder", home).is_err());
    }
}

#[cfg(test)]
mod sidebar_validation_tests {
    use super::*;
    #[test]
    fn sidebar_ui_fields_are_strictly_validated() {
        let mut s = SettingsDto::from(&dualfile_core::settings::Settings::default());
        assert!(validate_settings(&s).is_ok());
        s.sidebar_mode = "other".into();
        assert!(validate_settings(&s).is_err());
        s.sidebar_mode = "icons".into();
        s.sidebar_width = 401;
        assert!(validate_settings(&s).is_err());
        s.sidebar_width = 160;
        s.sidebar_collapsed = vec!["unknown".into()];
        assert!(validate_settings(&s).is_err());
        s.sidebar_collapsed = vec!["places".into()];
        for keys in [
            vec!["drive:/x".into(); 501],
            vec!["unknown:/x".into()],
            vec!["drive:/a\0b".into()],
        ] {
            s.sidebar_hidden = keys;
            assert!(validate_settings(&s).is_err());
        }
        // Desktop bookmarks are hidden by their opaque key, never by URL.
        s.sidebar_hidden = vec![
            "drive:/data".into(),
            "system:0123456789abcdef0123456789abcdef".into(),
        ];
        assert!(validate_settings(&s).is_ok());
    }
}

#[cfg(test)]
mod settings_window_size_validation_tests {
    use super::*;
    #[test]
    fn settings_window_size_fields_are_strictly_validated() {
        let mut s = SettingsDto::from(&dualfile_core::settings::Settings::default());
        assert!(validate_settings(&s).is_ok());
        for mode in ["ask", "always", "never"] {
            s.settings_window_size_mode = mode.into();
            assert!(validate_settings(&s).is_ok());
        }
        s.settings_window_size_mode = "sometimes".into();
        assert!(validate_settings(&s).is_err());
        s.settings_window_size_mode = "always".into();
        for (width, height, ok) in [
            (900, 700, true),
            (520, 420, true),
            (0, 0, true),
            (519, 700, false),
            (900, 419, false),
            (900, 0, false),
            (0, 700, false),
            (16385, 700, false),
        ] {
            s.settings_window_size = dualfile_core::settings::WindowSize { width, height };
            assert_eq!(validate_settings(&s).is_ok(), ok, "{width}x{height}");
        }
    }
}
