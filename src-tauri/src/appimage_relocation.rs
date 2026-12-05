//! Verified, opt-in AppImage relocation. The old file survives until the new UI is ready.
use crate::desktop_entry::{self, invalid, DesktopEntry, ID, MARKER};
use dualfile_core::{
    file_digest::fingerprint,
    packaging::{packaging, Packaging},
};
use serde::Serialize;
use std::{
    fs,
    io::{self, Read, Write},
    os::unix::{
        fs::{MetadataExt, PermissionsExt},
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::Manager;

const FROM: &str = "DUALFILE_RELOCATED_FROM";
const HANDOFF: &str = "DUALFILE_RELOCATION_HANDOFF";
pub static HANDOFF_FAILED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static OLD_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

#[derive(Serialize)]
pub struct Status {
    needed: bool,
    blocked: Option<String>,
    handoff_failed: bool,
    source: Option<PathBuf>,
    target: Option<PathBuf>,
}

fn status(home: &Path, image: Option<PathBuf>, flatpak: bool) -> io::Result<Status> {
    status_with(home, config_dir, image, flatpak)
}

fn config_dir(home: &Path) -> PathBuf {
    dualfile_core::packaging::desktop_dir(home, "XDG_CONFIG_HOME", ".config")
}

fn status_with(
    home: &Path,
    config: fn(&Path) -> PathBuf,
    image: Option<PathBuf>,
    flatpak: bool,
) -> io::Result<Status> {
    let mut result = Status {
        needed: false,
        blocked: None,
        handoff_failed: HANDOFF_FAILED.load(std::sync::atomic::Ordering::Relaxed),
        source: None,
        target: None,
    };
    if flatpak {
        return Ok(result);
    }
    let Some(image) = image.filter(|p| p.is_file()) else {
        return Ok(result);
    };
    let real_image = fs::canonicalize(&image)?;
    let home = fs::canonicalize(home)?;
    let applications = home.join("Applications");
    let real_applications = fs::canonicalize(&applications).unwrap_or(applications.clone());
    result.needed = fs::symlink_metadata(&applications).is_ok_and(|m| !m.is_dir())
        || !real_applications.is_dir()
        || !real_image.starts_with(real_applications);
    result.source = Some(image);
    result.target = Some(applications.join("Dualfile.AppImage"));
    if result.needed {
        if let Err(error) = preflight(
            &home,
            &config(&home),
            result.source.as_ref().unwrap(),
            result.target.as_ref().unwrap(),
        ) {
            eprintln!("AppImage relocation blocked: {error}");
            result.needed = false;
            result.blocked = Some(error_code(&error).into());
        }
    }
    Ok(result)
}

fn error_code(error: &io::Error) -> &'static str {
    eprintln!("AppImage relocation: {error}");
    match error.kind() {
        io::ErrorKind::AlreadyExists => "target_exists",
        io::ErrorKind::PermissionDenied => "permission_denied",
        _ => "failed",
    }
}

fn preflight(home: &Path, config: &Path, source: &Path, target: &Path) -> io::Result<()> {
    let desktop = DesktopEntry::new(home.to_owned())?;
    desktop_entry::quote_exec(source)?;
    desktop_entry::quote_exec(target)?;
    desktop.safe(target.parent().unwrap())?;
    desktop.safe(target)?;
    match fs::symlink_metadata(target.parent().unwrap()) {
        Ok(m) if !m.is_dir() => return Err(invalid("Applications is not a directory")),
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    match fs::symlink_metadata(target) {
        Ok(m) if !m.is_file() || fingerprint(source)? != fingerprint(target)? => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "Target differs",
            ));
        }
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let snapshots = references(home, config, &desktop)?;
    if snapshots[0].bytes.as_ref().is_some_and(|bytes| {
        !String::from_utf8_lossy(bytes)
            .lines()
            .any(|line| line == MARKER)
    }) {
        return Err(invalid("Foreign menu entry"));
    }
    Ok(())
}

#[tauri::command]
pub async fn appimage_relocation_status() -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(|| {
        // The mounted main UI calls this after both instance guards and application setup.
        if packaging() == Packaging::Flatpak
            || !std::env::var_os("APPIMAGE").is_some_and(|p| Path::new(&p).is_file())
        {
            return Ok(Status {
                needed: false,
                blocked: None,
                handoff_failed: HANDOFF_FAILED.load(std::sync::atomic::Ordering::Relaxed),
                source: None,
                target: None,
            });
        }
        if let Some(old) = OLD_FILE.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if let Err(e) = cleanup(&old) {
                log::warn!("Keeping previous AppImage: {e}");
            }
        }
        status(
            &desktop_entry::home()?,
            std::env::var_os("APPIMAGE").map(PathBuf::from),
            packaging() == Packaging::Flatpak,
        )
    })
    .await
    .map_err(|e| {
        eprintln!("AppImage relocation: {e}");
        "failed".to_owned()
    })?
    .map_err(|e: io::Error| error_code(&e).to_owned())
}

fn copy_image(desktop: &DesktopEntry, source: &Path, target: &Path) -> io::Result<bool> {
    desktop_entry::quote_exec(source)?;
    desktop_entry::quote_exec(target)?;
    desktop.safe(target)?;
    let dir = target.parent().unwrap();
    match fs::symlink_metadata(dir) {
        Ok(m) if !m.is_dir() => {
            return Err(invalid(
                "Applications must be a directory, not a file or symlink",
            ))
        }
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs::create_dir(dir)?;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o755))?;
        }
        Err(e) => return Err(e),
    }
    remove_stale_copies(dir)?;
    let expected = fingerprint(source)?;
    match fs::symlink_metadata(target) {
        Ok(m) => {
            if !m.is_file() || fingerprint(target)? != expected {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "File already exists / Datei existiert schon",
                ));
            }
            fs::set_permissions(target, fs::Permissions::from_mode(0o755))?;
            return Ok(false);
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut temp = tempfile::Builder::new()
        .prefix(".Dualfile-relocate-")
        .tempfile_in(dir)?;
    io::copy(&mut fs::File::open(source)?, &mut temp)?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(0o755))?;
    temp.as_file().sync_all()?;
    if fingerprint(temp.path())? != expected || fingerprint(source)? != expected {
        return Err(io::Error::other(
            "AppImage changed or copy verification failed",
        ));
    }
    desktop.safe(target)?;
    // Unlike rename(), publication cannot overwrite a file created since our check.
    publish(temp, target)?;
    Ok(true)
}

fn publish(temp: tempfile::NamedTempFile, target: &Path) -> io::Result<()> {
    temp.persist_noclobber(target).map_err(|e| e.error)?;
    if let Err(error) = fs::File::open(target.parent().unwrap()).and_then(|dir| dir.sync_all()) {
        fs::remove_file(target)?;
        return Err(error);
    }
    Ok(())
}

fn remove_stale_copies(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let meta = fs::symlink_metadata(entry.path())?;
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(".Dualfile-relocate-")
            && meta.is_file()
            && meta.uid() == unsafe { libc::geteuid() }
        {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

struct Snapshot {
    path: PathBuf,
    bytes: Option<Vec<u8>>,
}
impl Snapshot {
    fn read(desktop: &DesktopEntry, path: PathBuf) -> io::Result<Self> {
        desktop.safe(&path)?;
        let bytes = match fs::read(&path) {
            Ok(bytes) => Some(bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        Ok(Self { path, bytes })
    }
    fn restore(&self) -> io::Result<()> {
        match &self.bytes {
            Some(bytes) => desktop_entry::write_atomic(&self.path, bytes),
            None => match fs::remove_file(&self.path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            },
        }
    }
}

fn references(home: &Path, config: &Path, desktop: &DesktopEntry) -> io::Result<Vec<Snapshot>> {
    [
        desktop.entry(),
        desktop.icon(),
        config.join(format!("autostart/{ID}.desktop")),
        home.join(".local/share/dbus-1/services/org.freedesktop.FileManager1.service"),
    ]
    .into_iter()
    .map(|path| Snapshot::read(desktop, path))
    .collect()
}

fn rewrite_reference(
    snapshot: &Snapshot,
    source: &Path,
    target: &Path,
    service: bool,
) -> io::Result<()> {
    let Some(bytes) = &snapshot.bytes else {
        return Ok(());
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Ok(());
    };
    if !text.lines().any(|line| line == MARKER) {
        return Ok(());
    }
    let mut old = desktop_entry::quote_exec(source)?;
    let mut new = desktop_entry::quote_exec(target)?;
    if service {
        old = old.replace("%%", "%");
        new = new.replace("%%", "%");
    }
    let old = format!("Exec={old}");
    let new = format!("Exec={new}");
    let updated = text
        .split_inclusive('\n')
        .map(|line| {
            if let Some(tail) = line
                .strip_prefix(&old)
                .filter(|tail| tail.is_empty() || tail.starts_with([' ', '\n', '\r']))
            {
                format!("{new}{tail}")
            } else {
                line.to_owned()
            }
        })
        .collect::<String>();
    if updated != text {
        desktop_entry::write_atomic(&snapshot.path, updated.as_bytes())?;
    }
    Ok(())
}

fn relocate(
    home: &Path,
    config: &Path,
    source: &Path,
    target: &Path,
    start: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let desktop = DesktopEntry::new(home.to_owned())?;
    desktop.safe(target)?;
    // Read every file before changing anything, including foreign entries we must retain.
    let snapshots = references(home, config, &desktop)?;
    let permissions = fs::symlink_metadata(target).ok().map(|m| m.permissions());
    let created = copy_image(&desktop, source, target)?;
    let result = (|| {
        desktop.install(target)?;
        rewrite_reference(&snapshots[2], source, target, false)?;
        rewrite_reference(&snapshots[3], source, target, true)?;
        start()
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for snapshot in snapshots.iter().rev() {
            // Avoid touching unchanged (especially foreign) files on rollback.
            if fs::read(&snapshot.path).ok() != snapshot.bytes {
                if let Err(e) = snapshot.restore() {
                    failures.push(e.to_string());
                }
            }
        }
        if let Some(permissions) = permissions {
            if let Err(e) = fs::set_permissions(target, permissions) {
                failures.push(e.to_string());
            }
        }
        if created {
            if let Err(e) = fs::remove_file(target) {
                failures.push(e.to_string());
            }
        }
        if !failures.is_empty() {
            return Err(io::Error::other(format!(
                "{error}; rollback: {}",
                failures.join("; ")
            )));
        }
        return Err(error);
    }
    Ok(())
}

fn cleanup_file(home: &Path, old: &Path, current: &Path, uid: u32) -> io::Result<()> {
    let home = fs::canonicalize(home)?;
    let current = fs::canonicalize(current)?;
    let desktop = DesktopEntry::new(home.clone())?;
    desktop.safe(&home.join("Applications"))?;
    if !home.join("Applications").is_dir() || !current.starts_with(home.join("Applications")) {
        return Ok(());
    }
    let meta = match fs::symlink_metadata(old) {
        Ok(meta) => meta,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if !meta.is_file() || meta.uid() != uid || fs::canonicalize(old)? == current {
        return Ok(());
    }
    if foreign_launcher(home.as_path(), old)? {
        eprintln!("Keeping previous AppImage: another launcher references it");
        return Ok(());
    }
    if fingerprint(old)? == fingerprint(&current)? {
        let now = fs::symlink_metadata(old)?;
        if now.dev() == meta.dev()
            && now.ino() == meta.ino()
            && now.len() == meta.len()
            && now.mtime_nsec() == meta.mtime_nsec()
            && now.mtime() == meta.mtime()
        {
            fs::remove_file(old)?;
        }
    }
    Ok(())
}
fn foreign_launcher(home: &Path, old: &Path) -> io::Result<bool> {
    let raw = old.to_string_lossy();
    let quoted = desktop_entry::quote_exec(old)?;
    for dir in [home.join(".local/share/applications"), home.join("Desktop")] {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().is_none_or(|ext| ext != "desktop") {
                continue;
            }
            let text = fs::read_to_string(path)?;
            if !text.lines().any(|line| line == MARKER)
                && text.lines().any(|line| {
                    line.trim_start()
                        .strip_prefix("Exec=")
                        .or_else(|| line.trim_start().strip_prefix("TryExec="))
                        .is_some_and(|value| {
                            value.contains(raw.as_ref()) || value.contains(&quoted)
                        })
                })
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn process_running(stat: &str) -> bool {
    stat.rsplit_once(") ")
        .is_none_or(|(_, tail)| !tail.starts_with('Z'))
}

fn cleanup(old: &Path) -> io::Result<()> {
    if packaging() == Packaging::Flatpak {
        return Ok(());
    }
    let Some(current) = std::env::var_os("APPIMAGE") else {
        return Ok(());
    };
    cleanup_file(&desktop_entry::home()?, old, Path::new(&current), unsafe {
        libc::geteuid()
    })
}

/// Runs before GTK, Tokio and either instance guard. Remove one-shot environment values
/// before any other threads can inherit them; a failed handoff never deletes the source.
pub fn receive_handoff() -> io::Result<()> {
    let old = std::env::var_os(FROM).map(PathBuf::from);
    let handoff = std::env::var_os(HANDOFF);
    std::env::remove_var(FROM);
    std::env::remove_var(HANDOFF);
    if packaging() == Packaging::Flatpak {
        return Ok(());
    }
    let Some(old) = old else {
        return Ok(());
    };
    let status = status(
        &desktop_entry::home()?,
        std::env::var_os("APPIMAGE").map(PathBuf::from),
        false,
    )?;
    if status.source.is_none()
        || !fs::canonicalize(status.source.as_ref().unwrap())?
            .starts_with(fs::canonicalize(desktop_entry::home()?)?.join("Applications"))
    {
        return Ok(());
    }
    if let Some(socket) = handoff {
        let mut stream = UnixStream::connect(socket)?;
        stream.set_read_timeout(Some(Duration::from_secs(30)))?;
        stream.write_all(b"ready")?;
        let mut pid = [0; 4];
        stream.read_exact(&mut pid)?;
        let pid = u32::from_le_bytes(pid);
        let deadline = Instant::now() + Duration::from_secs(30);
        while fs::read_to_string(format!("/proc/{pid}/stat"))
            .is_ok_and(|stat| process_running(&stat))
        {
            if Instant::now() >= deadline {
                return Err(io::Error::other("Previous Dualfile did not exit"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    *OLD_FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(old);
    Ok(())
}

fn spawn_waiting(source: &Path, target: &Path) -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let socket = dir.path().join("handoff");
    let listener = UnixListener::bind(&socket)?;
    listener.set_nonblocking(true)?;
    let mut command = std::process::Command::new(target);
    dualfile_core::appenv::apply_clean_env(&mut command);
    dualfile_core::appenv::apply_external_current_dir(&mut command);
    command
        .process_group(0)
        .env(FROM, source)
        .env(HANDOFF, socket);
    let mut child = command.spawn()?;
    let result = wait_ready(&listener, &mut child, Duration::from_secs(20));
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn wait_ready(
    listener: &UnixListener,
    child: &mut std::process::Child,
    timeout: Duration,
) -> io::Result<()> {
    let deadline = Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                stream.set_read_timeout(Some(timeout.min(Duration::from_secs(5))))?;
                let mut ready = [0; 5];
                stream.read_exact(&mut ready)?;
                if &ready != b"ready" {
                    return Err(io::Error::other("Invalid relocation handoff"));
                }
                stream.write_all(&std::process::id().to_le_bytes())?;
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
            Err(e) => return Err(e),
        }
        if child.try_wait()?.is_some() || Instant::now() >= deadline {
            return Err(io::Error::other("New AppImage could not start"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[tauri::command]
pub async fn appimage_relocate(
    app: tauri::AppHandle,
    state: tauri::State<'_, std::sync::Arc<crate::state::AppState>>,
) -> Result<(), String> {
    {
        let mut gate = crate::system::INSTALLING.write().map_err(|_| "failed")?;
        if *gate
            || state.active_jobs_count() != 0
            || crate::system::DOWNLOAD_CANCEL
                .lock()
                .map_err(|_| "failed")?
                .is_some()
        {
            return Err("busy".into());
        }
        if app
            .get_webview_window(crate::settings_window::SETTINGS_LABEL)
            .is_some()
        {
            return Err("settings_open".into());
        }
        *gate = true;
    }
    let result = tauri::async_runtime::spawn_blocking(|| {
        let home = fs::canonicalize(desktop_entry::home()?)?;
        let status = status(
            &home,
            std::env::var_os("APPIMAGE").map(PathBuf::from),
            packaging() == Packaging::Flatpak,
        )?;
        if !status.needed {
            return Err(invalid("AppImage relocation is not needed"));
        }
        let source = status.source.unwrap();
        let target = status.target.unwrap();
        let config = dualfile_core::packaging::desktop_dir(&home, "XDG_CONFIG_HOME", ".config");
        relocate(&home, &config, &source, &target, || {
            spawn_waiting(&source, &target)
        })
    })
    .await
    .map_err(|e| {
        eprintln!("AppImage relocation: {e}");
        "failed".to_owned()
    })
    .and_then(|r| r.map_err(|e| error_code(&e).to_owned()));
    if result.is_ok() {
        crate::window_state::save(&app);
        app.exit(0);
    } else {
        *crate::system::INSTALLING
            .write()
            .unwrap_or_else(|e| e.into_inner()) = false;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    // The tests use their own home, so they must not read XDG_CONFIG_HOME of the machine.
    fn status(home: &Path, image: Option<PathBuf>, flatpak: bool) -> io::Result<Status> {
        status_with(home, |h| h.join(".config"), image, flatpak)
    }
    fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let source = home.path().join("Downloads/Version.AppImage");
        fs::create_dir(source.parent().unwrap()).unwrap();
        fs::write(&source, b"AppImage contents").unwrap();
        let target = home.path().join("Applications/Dualfile.AppImage");
        (home, source, target)
    }
    #[test]
    fn status_blocks_collisions_invalid_paths_and_foreign_menu() {
        for case in 0..6 {
            let (home, source, target) = fixture();
            match case {
                0 => {
                    write(&target, "foreign");
                }
                1 => {
                    fs::write(target.parent().unwrap(), b"file").unwrap();
                }
                2 => {
                    std::os::unix::fs::symlink(
                        home.path().join("Downloads"),
                        target.parent().unwrap(),
                    )
                    .unwrap();
                }
                3 => {
                    write(
                        &DesktopEntry::new(home.path().into()).unwrap().entry(),
                        "foreign",
                    );
                }
                4 => {
                    std::os::unix::fs::symlink("/tmp", home.path().join(".local")).unwrap();
                }
                _ => {
                    fs::create_dir(target.parent().unwrap()).unwrap();
                    std::os::unix::fs::symlink(&source, &target).unwrap();
                }
            }
            let result = status(home.path(), Some(source), false).unwrap();
            assert!(!result.needed, "case {case}");
            assert!(result.blocked.is_some(), "case {case}");
        }
        let (home, source, target) = fixture();
        write(&target, "AppImage contents");
        assert!(status(home.path(), Some(source), false).unwrap().needed);
        let bad = home.path().join("bad\npath");
        fs::write(&bad, b"image").unwrap();
        assert!(status(home.path(), Some(bad), false)
            .unwrap()
            .blocked
            .is_some());
    }

    #[test]
    fn permits_config_and_local_parent_symlinks_within_home() {
        let (home, source, target) = fixture();
        for name in [".config", ".local"] {
            let real = home.path().join(format!("real{name}"));
            fs::create_dir(&real).unwrap();
            std::os::unix::fs::symlink(real, home.path().join(name)).unwrap();
        }
        let config = home.path().join(".config");
        let auto = config.join(format!("autostart/{ID}.desktop"));
        write(&auto, &crate::autostart::render(&source, true).unwrap());
        assert!(
            status(home.path(), Some(source.clone()), false)
                .unwrap()
                .needed
        );
        relocate(home.path(), &config, &source, &target, || Ok(())).unwrap();
        assert!(fs::read_to_string(auto)
            .unwrap()
            .contains(target.to_str().unwrap()));
    }

    #[test]
    fn foreign_exec_and_tryexec_preserve_old_image() {
        for dir in ["Desktop", ".local/share/applications"] {
            for key in ["Exec", "TryExec"] {
                let (home, source, target) = fixture();
                let desktop = DesktopEntry::new(home.path().into()).unwrap();
                copy_image(&desktop, &source, &target).unwrap();
                let launcher = home.path().join(dir).join("gear-lever.desktop");
                write(
                    &launcher,
                    &format!("{key}={} %U\n", desktop_entry::quote_exec(&source).unwrap()),
                );
                let uid = fs::metadata(&source).unwrap().uid();
                cleanup_file(home.path(), &source, &target, uid).unwrap();
                assert!(source.exists());
                fs::remove_file(launcher).unwrap();
                cleanup_file(home.path(), &source, &target, uid).unwrap();
                assert!(!source.exists());
            }
        }
    }

    #[test]
    fn identical_distinct_files_outside_applications_are_not_deleted() {
        let (home, source, _) = fixture();
        let current = source.with_file_name("other.AppImage");
        fs::copy(&source, &current).unwrap();
        fs::create_dir(home.path().join("Applications")).unwrap();
        cleanup_file(
            home.path(),
            &source,
            &current,
            fs::metadata(&source).unwrap().uid(),
        )
        .unwrap();
        assert!(source.exists());
    }

    #[test]
    fn publication_race_preserves_competing_target_and_cleans_temp() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("Dualfile.AppImage");
        let mut temp = tempfile::Builder::new()
            .prefix(".Dualfile-relocate-")
            .tempfile_in(dir.path())
            .unwrap();
        temp.write_all(b"ours").unwrap();
        fs::write(&target, b"competitor").unwrap();
        assert!(publish(temp, &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"competitor");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn next_copy_removes_only_owned_regular_relocation_remnants() {
        let (home, source, target) = fixture();
        fs::create_dir(target.parent().unwrap()).unwrap();
        let stale = target.with_file_name(".Dualfile-relocate-stale");
        fs::write(&stale, b"partial").unwrap();
        let unrelated = target.with_file_name(".other-temp");
        fs::write(&unrelated, b"keep").unwrap();
        copy_image(
            &DesktopEntry::new(home.path().into()).unwrap(),
            &source,
            &target,
        )
        .unwrap();
        assert!(!stale.exists());
        assert!(unrelated.exists());
    }

    #[test]
    fn zombie_is_finished_even_with_parentheses_in_process_name() {
        assert!(!process_running("123 (app (test)) Z 1 2 3"));
        assert!(process_running("123 (app) S 1 2 3"));
    }

    #[test]
    fn handshake_ready_timeout_early_exit_and_invalid_ready() {
        for mode in ["ready", "timeout", "exit", "wrong"] {
            let dir = tempfile::tempdir().unwrap();
            let socket = dir.path().join("socket");
            let listener = UnixListener::bind(&socket).unwrap();
            listener.set_nonblocking(true).unwrap();
            let mut child = std::process::Command::new("sh")
                .args(["-c", if mode == "exit" { "exit 0" } else { "sleep 5" }])
                .process_group(0)
                .spawn()
                .unwrap();
            assert_eq!(
                unsafe { libc::getpgid(child.id() as i32) },
                child.id() as i32
            );
            let peer = if mode == "ready" || mode == "wrong" {
                Some(std::thread::spawn(move || {
                    let mut stream = UnixStream::connect(socket).unwrap();
                    stream
                        .write_all(if mode == "ready" { b"ready" } else { b"wrong" })
                        .unwrap();
                    if mode == "ready" {
                        let mut pid = [0; 4];
                        stream.read_exact(&mut pid).unwrap();
                        assert_eq!(u32::from_le_bytes(pid), std::process::id());
                    }
                }))
            } else {
                None
            };
            let result = wait_ready(&listener, &mut child, Duration::from_millis(200));
            let _ = child.kill();
            let _ = child.wait();
            if let Some(peer) = peer {
                peer.join().unwrap();
            }
            assert_eq!(result.is_ok(), mode == "ready", "{mode}");
        }
    }

    #[test]
    fn asks_only_for_regular_appimages_outside_real_applications() {
        let (home, source, target) = fixture();
        assert!(!status(home.path(), None, false).unwrap().needed);
        assert!(
            !status(home.path(), Some(home.path().into()), false)
                .unwrap()
                .needed
        );
        assert!(
            !status(home.path(), Some(source.clone()), true)
                .unwrap()
                .needed
        );
        assert!(
            status(home.path(), Some(source.clone()), false)
                .unwrap()
                .needed
        );
        fs::create_dir(target.parent().unwrap()).unwrap();
        let renamed = target.with_file_name("Any name.AppImage");
        fs::copy(source, &renamed).unwrap();
        let link = home.path().join("alias");
        std::os::unix::fs::symlink(&renamed, &link).unwrap();
        assert!(!status(home.path(), Some(link), false).unwrap().needed);
        assert!(!status(home.path(), Some(renamed), false).unwrap().needed);
    }
    #[test]
    fn verified_copy_permissions_reuse_and_foreign_collision() {
        let (home, source, target) = fixture();
        let desktop = DesktopEntry::new(home.path().into()).unwrap();
        assert!(copy_image(&desktop, &source, &target).unwrap());
        assert_eq!(fingerprint(&source).unwrap(), fingerprint(&target).unwrap());
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert_eq!(
            fs::metadata(target.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        assert!(!copy_image(&desktop, &source, &target).unwrap());
        fs::write(&target, b"foreign").unwrap();
        assert!(copy_image(&desktop, &source, &target).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"foreign");
        assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 1);
        assert!(source.exists());
    }
    #[test]
    fn rejects_symlink_and_file_destination_without_changes() {
        for symlink in [false, true] {
            let (home, source, target) = fixture();
            let outside = tempfile::tempdir().unwrap();
            if symlink {
                std::os::unix::fs::symlink(outside.path(), target.parent().unwrap()).unwrap();
            } else {
                fs::write(target.parent().unwrap(), b"file").unwrap();
            }
            let desktop = DesktopEntry::new(home.path().into()).unwrap();
            assert!(copy_image(&desktop, &source, &target).is_err());
            assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        }
        let (home, source, target) = fixture();
        fs::create_dir(target.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&source, &target).unwrap();
        assert!(copy_image(
            &DesktopEntry::new(home.path().into()).unwrap(),
            &source,
            &target
        )
        .is_err());
    }
    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    #[test]
    fn updates_menu_and_only_managed_old_references_preserving_disabled_autostart() {
        for owned in [false, true] {
            let (home, source, target) = fixture();
            let config = home.path().join(".config");
            let desktop = DesktopEntry::new(home.path().into()).unwrap();
            let auto = config.join(format!("autostart/{ID}.desktop"));
            let service = home
                .path()
                .join(".local/share/dbus-1/services/org.freedesktop.FileManager1.service");
            let text = format!(
                "{}Hidden=true\n",
                crate::autostart::render(&source, true).unwrap()
            );
            let text = if owned {
                text
            } else {
                text.replace(MARKER, "X-Other=true")
            };
            write(&auto, &text);
            let dbus = format!(
                "[D-BUS Service]\nExec={}\n{}\n",
                desktop_entry::quote_exec(&source).unwrap(),
                if owned { MARKER } else { "X-Other=true" }
            );
            write(&service, &dbus);
            relocate(home.path(), &config, &source, &target, || Ok(())).unwrap();
            assert_eq!(
                fs::read_to_string(desktop.entry()).unwrap(),
                desktop_entry::render(&target).unwrap()
            );
            assert!(desktop.icon().exists());
            for path in [&auto, &service] {
                let result = fs::read_to_string(path).unwrap();
                assert!(result.contains(if owned {
                    target.to_str().unwrap()
                } else {
                    source.to_str().unwrap()
                }));
            }
            assert!(fs::read_to_string(auto).unwrap().contains("Hidden=true"));
            assert!(source.exists());
        }
    }
    #[test]
    fn menu_and_restart_failures_roll_back_without_temporary_files() {
        for fail_menu in [false, true] {
            let (home, source, target) = fixture();
            let desktop = DesktopEntry::new(home.path().into()).unwrap();
            if fail_menu {
                write(&desktop.entry(), "foreign");
            } else {
                desktop.install(&source).unwrap();
            }
            let before = fs::read(desktop.entry()).unwrap();
            assert!(relocate(
                home.path(),
                &home.path().join(".config"),
                &source,
                &target,
                || Err(io::Error::other("restart failed"))
            )
            .is_err());
            assert_eq!(fs::read(desktop.entry()).unwrap(), before);
            assert_eq!(fs::read_dir(target.parent().unwrap()).unwrap().count(), 0);
            assert!(source.exists());
        }
    }
    #[test]
    fn deletion_requires_identical_owned_regular_old_file_and_new_location() {
        let (home, source, target) = fixture();
        let desktop = DesktopEntry::new(home.path().into()).unwrap();
        copy_image(&desktop, &source, &target).unwrap();
        let uid = fs::metadata(&source).unwrap().uid();
        cleanup_file(home.path(), &source, &target, uid.wrapping_add(1)).unwrap();
        assert!(source.exists());
        cleanup_file(home.path(), &source, &source, uid).unwrap();
        assert!(source.exists());
        cleanup_file(home.path(), &target, &target, uid).unwrap();
        assert!(target.exists());
        let link = home.path().join("link");
        std::os::unix::fs::symlink(&source, &link).unwrap();
        cleanup_file(home.path(), &link, &target, uid).unwrap();
        assert!(link.exists());
        fs::write(&source, b"changed").unwrap();
        cleanup_file(home.path(), &source, &target, uid).unwrap();
        assert!(source.exists());
        fs::copy(&target, &source).unwrap();
        cleanup_file(home.path(), &source, &target, uid).unwrap();
        assert!(!source.exists());
        cleanup_file(home.path(), &source, &target, uid).unwrap();
    }
}
