//! Explicit, reversible user-local default-folder integration. State is also a recovery
//! journal: if a write fails, disabling retries restoration rather than forgetting it.
use crate::desktop_entry::{self, invalid, write_atomic, DesktopEntry, ID, MARKER};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

static LOCK: Mutex<()> = Mutex::new(());
const SERVICE: &str = "org.freedesktop.FileManager1.service";
#[derive(Serialize, Deserialize)]
struct Saved {
    previous: String,
    created_desktop: bool,
}
struct Integration {
    desktop: DesktopEntry,
    home: PathBuf,
}
impl Integration {
    fn new(home: PathBuf) -> io::Result<Self> {
        let home = fs::canonicalize(home)?;
        Ok(Self {
            desktop: DesktopEntry::new(home.clone())?,
            home,
        })
    }
    fn state(&self) -> PathBuf {
        self.home
            .join(".local/share/dualfile/folder-integration.json")
    }
    fn service(&self) -> PathBuf {
        self.home.join(".local/share/dbus-1/services").join(SERVICE)
    }
    fn read(&self, path: &Path) -> io::Result<Option<String>> {
        self.desktop.safe(path)?;
        match fs::read_to_string(path) {
            Ok(s) => Ok(Some(s)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn saved(&self) -> io::Result<Option<Saved>> {
        self.read(&self.state())?
            .map(|s| serde_json::from_str(&s).map_err(io::Error::other))
            .transpose()
    }
    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        self.desktop.safe(path)?;
        fs::create_dir_all(path.parent().unwrap())?;
        self.desktop.safe(path)?;
        write_atomic(path, text.as_bytes())
    }
    fn check_service(&self) -> io::Result<()> {
        if self
            .read(&self.service())?
            .is_some_and(|s| !s.lines().any(|line| line == MARKER))
        {
            return Err(invalid(
                "FileManager1 activation file belongs to another application",
            ));
        }
        Ok(())
    }
    fn refresh(&self, exe: &Path) -> io::Result<()> {
        if self.saved()?.is_none() {
            return Ok(());
        }
        self.check_service()?;
        // status() calls this on every query: rewrite only what actually differs.
        if self.desktop.exists()? {
            self.desktop.refresh(exe)?;
        } else {
            self.desktop.install(exe)?;
        }
        let service = render_service(exe)?;
        if self.read(&self.service())?.as_deref() != Some(service.as_str()) {
            self.write(&self.service(), &service)?;
        }
        Ok(())
    }
    fn set(&self, enabled: bool, exe: &Path, mime: &impl Mime) -> io::Result<()> {
        if enabled {
            self.check_service()?;
            let service = render_service(exe)?;
            if self.saved()?.is_none() {
                // If Dualfile is already the default (state file lost), "restoring" it would
                // keep it as default forever: remember "no previous default" instead.
                let mut previous = mime.query()?;
                if previous == format!("{ID}.desktop") {
                    previous.clear();
                }
                let created_desktop = !self.desktop.exists()?;
                self.write(
                    &self.state(),
                    &serde_json::to_string(&Saved {
                        previous,
                        created_desktop,
                    })?,
                )?;
            }
            self.desktop.install(exe)?;
            self.write(&self.service(), &service)?;
            mime.set(&format!("{ID}.desktop"))?;
        } else if let Some(saved) = self.saved()? {
            // Do not undo a later choice made in another application.
            if mime.query()? == format!("{ID}.desktop") {
                if saved.previous.is_empty() {
                    mime.clear()?;
                } else {
                    mime.set(&saved.previous)?;
                }
            }
            self.check_service()?;
            if self.read(&self.service())?.is_some() {
                fs::remove_file(self.service())?;
            }
            if saved.created_desktop {
                self.desktop.remove()?;
            }
            fs::remove_file(self.state())?;
        }
        Ok(())
    }
}
fn render_service(exe: &Path) -> io::Result<String> {
    // Both formats unescape the entry value before parsing Exec arguments; D-Bus alone
    // has no % field codes. Reuse the two-stage escaping without percent doubling.
    let exec = desktop_entry::quote_exec(exe)?.replace("%%", "%");
    Ok(format!(
        "[D-BUS Service]\nName=org.freedesktop.FileManager1\nExec={exec}\n{MARKER}\n"
    ))
}

trait Mime {
    fn query(&self) -> io::Result<String>;
    fn set(&self, id: &str) -> io::Result<()>;
    fn clear(&self) -> io::Result<()>;
}
struct Xdg<'a>(&'a Integration);
impl Xdg<'_> {
    fn dirs(&self) -> io::Result<(PathBuf, PathBuf)> {
        let config = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.0.home.join(".config"));
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| self.0.home.join(".local/share"));
        self.0.desktop.safe(&config)?;
        self.0.desktop.safe(&data)?;
        Ok((config, data))
    }
    fn files(&self) -> io::Result<Vec<PathBuf>> {
        let (config, data) = self.dirs()?;
        let mut names = vec!["mimeapps.list".to_string()];
        for desktop in std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .split(':')
        {
            if !desktop.is_empty()
                && desktop
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                names.push(format!("{}-mimeapps.list", desktop.to_lowercase()));
            }
        }
        let files: Vec<_> = [config, data.join("applications")]
            .into_iter()
            .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
            .collect();
        for path in &files {
            self.0.desktop.safe(path)?;
        }
        Ok(files)
    }
    fn run(&self, args: &[&str]) -> io::Result<String> {
        self.files()?; // xdg-mime may only write real paths beneath this user's home.
        let mut command = Command::new("xdg-mime");
        dualfile_core::appenv::apply_clean_env(&mut command);
        let output = command.args(args).output()?;
        if !output.status.success() {
            return Err(io::Error::other(
                String::from_utf8_lossy(&output.stderr).into_owned(),
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
}
impl Mime for Xdg<'_> {
    fn query(&self) -> io::Result<String> {
        self.run(&["query", "default", "inode/directory"])
    }
    fn set(&self, id: &str) -> io::Result<()> {
        if !id.ends_with(".desktop")
            || id.starts_with('-')
            || id.contains('/')
            || id.chars().any(char::is_control)
        {
            return Err(invalid("Invalid desktop ID"));
        }
        self.run(&["default", id, "inode/directory"])?;
        if self.query()? != id {
            return Err(io::Error::other(
                "The desktop did not accept the folder association",
            ));
        }
        Ok(())
    }
    fn clear(&self) -> io::Result<()> {
        for path in self.files()? {
            if let Some(text) = self.0.read(&path)? {
                let next = remove_our_mime(&text);
                if next != text {
                    self.0.write(&path, &next)?;
                }
            }
        }
        Ok(())
    }
}
fn remove_our_mime(text: &str) -> String {
    let id = format!("{ID}.desktop");
    text.split_inclusive('\n')
        .filter_map(|line| {
            let Some(value) = line.trim().strip_prefix("inode/directory=") else {
                return Some(line.to_owned());
            };
            let values: Vec<_> = value
                .split(';')
                .filter(|v| !v.is_empty() && *v != id)
                .collect();
            if values.is_empty() {
                None
            } else {
                Some(format!("inode/directory={};\n", values.join(";")))
            }
        })
        .collect()
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    enabled: bool,
    other_owner: bool,
    error: Option<String>,
}
pub fn status() -> Status {
    if dualfile_core::packaging::packaging() == dualfile_core::packaging::Packaging::Flatpak {
        return Status::default();
    }
    let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut status = Status::default();
    let result = (|| -> io::Result<()> {
        let entry = Integration::new(desktop_entry::home()?)?;
        status.enabled = entry.saved()?.is_some();
        entry.refresh(&desktop_entry::integration_executable()?)?;
        Ok(())
    })();
    status.error = result.err().map(|e| e.to_string());
    #[cfg(target_os = "linux")]
    {
        status.other_owner = crate::filemanager1::other_owner();
    }
    status
}
#[tauri::command]
pub async fn folder_integration_set(enabled: bool) -> Result<(), String> {
    if dualfile_core::packaging::packaging() == dualfile_core::packaging::Packaging::Flatpak {
        return Err("Unavailable in Flatpak".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _gate = crate::system::integration_gate()?;
        let _lock = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let entry = Integration::new(desktop_entry::home()?)?;
        entry.set(
            enabled,
            &desktop_entry::integration_executable()?,
            &Xdg(&entry),
        )
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e: io::Error| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    struct Fake(RefCell<String>);
    impl Mime for Fake {
        fn query(&self) -> io::Result<String> {
            Ok(self.0.borrow().clone())
        }
        fn set(&self, id: &str) -> io::Result<()> {
            *self.0.borrow_mut() = id.into();
            Ok(())
        }
        fn clear(&self) -> io::Result<()> {
            self.0.borrow_mut().clear();
            Ok(())
        }
    }
    #[test]
    fn installed_appimage_keeps_all_launchers_when_another_copy_runs() {
        use crate::autostart::{Autostart, Mode};
        for case in [
            "downloads",
            "other-name",
            "target",
            "missing",
            "symlink",
            "other-symlink",
        ] {
            let home = tempfile::tempdir().unwrap();
            let target = home.path().join("Applications/Dualfile.AppImage");
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            if case != "missing" {
                fs::write(&target, b"installed").unwrap();
            }
            let download = home.path().join("Downloads/Dualfile.AppImage");
            fs::create_dir_all(download.parent().unwrap()).unwrap();
            fs::write(&download, b"download").unwrap();
            let running = match case {
                "target" => target.clone(),
                "other-name" => {
                    let path = target.with_file_name("Dualfile-new.AppImage");
                    fs::write(&path, b"other").unwrap();
                    path
                }
                "symlink" | "other-symlink" => {
                    let link = home.path().join("link.AppImage");
                    std::os::unix::fs::symlink(
                        if case == "symlink" {
                            &target
                        } else {
                            &download
                        },
                        &link,
                    )
                    .unwrap();
                    link
                }
                _ => download,
            };
            let protected = matches!(case, "downloads" | "other-name" | "other-symlink");
            let initial = if protected {
                target.clone()
            } else {
                home.path().join("old.AppImage")
            };
            let entry = Integration::new(home.path().into()).unwrap();
            let mime = Fake(RefCell::new("org.kde.dolphin.desktop".into()));
            entry.set(true, &initial, &mime).unwrap();
            let autostart = Autostart::new(&home.path().join(".config"));
            autostart.set(Mode::Minimized, &initial).unwrap();
            let paths = [
                entry.desktop.entry(),
                entry.service(),
                home.path().join(format!(".config/autostart/{ID}.desktop")),
            ];
            let before = paths.each_ref().map(|p| fs::read(p).unwrap());

            let exe =
                desktop_entry::integration_executable_from(home.path(), running.clone()).unwrap();
            assert_eq!(exe, if protected { target } else { running }, "{case}");
            entry.desktop.migrate(&exe).unwrap();
            autostart.migrate(&exe).unwrap();
            entry.desktop.refresh(&exe).unwrap();
            autostart.refresh(&exe).unwrap();
            entry.refresh(&exe).unwrap();
            for (path, original) in paths.iter().zip(before) {
                let after = fs::read(path).unwrap();
                if protected {
                    assert_eq!(after, original, "{case}: {}", path.display());
                } else {
                    assert_ne!(after, original, "{case}");
                    assert!(
                        String::from_utf8(after)
                            .unwrap()
                            .contains(&desktop_entry::quote_exec(&exe).unwrap()),
                        "{case}"
                    );
                }
            }
            assert_eq!(autostart.mode().unwrap(), Mode::Minimized);
        }
    }

    #[test]
    fn opt_in_refresh_and_one_click_undo() {
        let home = tempfile::tempdir().unwrap();
        let entry = Integration::new(home.path().into()).unwrap();
        let mime = Fake(RefCell::new("org.kde.dolphin.desktop".into()));
        let old = Path::new("/old/Dualfile.AppImage");
        entry.refresh(old).unwrap();
        assert!(!entry.service().exists());
        entry.set(true, old, &mime).unwrap();
        entry.set(true, old, &mime).unwrap(); // original choice survives repeated enable
        entry.refresh(Path::new("/new/Dualfile.AppImage")).unwrap();
        assert!(fs::read_to_string(entry.service())
            .unwrap()
            .contains("/new/Dualfile.AppImage"));
        entry.set(false, old, &mime).unwrap();
        assert_eq!(mime.query().unwrap(), "org.kde.dolphin.desktop");
        assert!(!entry.service().exists() && !entry.state().exists());
    }
    #[test]
    fn foreign_files_symlinks_and_later_choices_are_preserved() {
        let home = tempfile::tempdir().unwrap();
        let entry = Integration::new(home.path().into()).unwrap();
        let mime = Fake(RefCell::new(String::new()));
        assert!(entry.desktop.safe(&entry.home.join("../escape")).is_err());
        let exe = Path::new("/app");
        entry.write(&entry.service(), "foreign").unwrap();
        assert!(entry.set(true, exe, &mime).is_err());
        assert!(!entry.state().exists());
        fs::remove_file(entry.service()).unwrap();
        std::os::unix::fs::symlink(home.path().join("elsewhere"), entry.service()).unwrap();
        assert!(entry.set(true, exe, &mime).is_err());
        fs::remove_file(entry.service()).unwrap();
        entry.set(true, exe, &mime).unwrap();
        mime.set("other.desktop").unwrap();
        entry.set(false, exe, &mime).unwrap();
        assert_eq!(mime.query().unwrap(), "other.desktop");
    }
    #[test]
    fn failed_default_write_keeps_the_recovery_journal() {
        struct Fails;
        impl Mime for Fails {
            fn query(&self) -> io::Result<String> {
                Ok("previous.desktop".into())
            }
            fn set(&self, _: &str) -> io::Result<()> {
                Err(io::Error::other("write failed"))
            }
            fn clear(&self) -> io::Result<()> {
                unreachable!()
            }
        }
        let home = tempfile::tempdir().unwrap();
        let entry = Integration::new(home.path().into()).unwrap();
        assert!(entry.set(true, Path::new("/app"), &Fails).is_err());
        assert_eq!(entry.saved().unwrap().unwrap().previous, "previous.desktop");
        let mime = Fake(RefCell::new(format!("{ID}.desktop")));
        entry.set(false, Path::new("/app"), &mime).unwrap();
        assert_eq!(mime.query().unwrap(), "previous.desktop");
        assert!(!entry.state().exists() && !entry.service().exists());
    }

    #[test]
    fn no_previous_default_is_restored_and_unrelated_mime_lines_survive() {
        let home = tempfile::tempdir().unwrap();
        let entry = Integration::new(home.path().into()).unwrap();
        let mime = Fake(RefCell::new(String::new()));
        entry.set(true, Path::new("/app"), &mime).unwrap();
        entry.set(false, Path::new("/app"), &mime).unwrap();
        assert_eq!(mime.query().unwrap(), "");
        assert_eq!(remove_our_mime("[Default Applications]\ninode/directory=com.dualfileapp.Dualfile.desktop;\ntext/plain=editor.desktop;\n"), "[Default Applications]\ntext/plain=editor.desktop;\n");
        assert!(render_service(Path::new("/bad\npath")).is_err());
        assert!(render_service(Path::new("/a % b"))
            .unwrap()
            .contains("Exec=\"/a % b\""));
    }
    #[test]
    fn default_already_ours_without_state_is_cleared_on_disable() {
        let home = tempfile::tempdir().unwrap();
        let entry = Integration::new(home.path().into()).unwrap();
        let mime = Fake(RefCell::new(format!("{ID}.desktop")));
        entry.set(true, Path::new("/app"), &mime).unwrap();
        entry.set(false, Path::new("/app"), &mime).unwrap();
        assert_eq!(mime.query().unwrap(), "");
    }
    #[test]
    fn refresh_leaves_unchanged_files_alone() {
        use std::os::unix::fs::MetadataExt;
        let home = tempfile::tempdir().unwrap();
        let entry = Integration::new(home.path().into()).unwrap();
        let mime = Fake(RefCell::new(String::new()));
        let exe = Path::new("/app");
        entry.set(true, exe, &mime).unwrap();
        let ino = |p: PathBuf| fs::metadata(p).unwrap().ino();
        let (service, desktop) = (ino(entry.service()), ino(entry.desktop.entry()));
        entry.refresh(exe).unwrap();
        assert_eq!(service, ino(entry.service()));
        assert_eq!(desktop, ino(entry.desktop.entry()));
    }
}
