//! The freedesktop `org.freedesktop.FileManager1` service ("Show in folder" of Chromium, Electron
//! apps and others). It only opens folders and files in Dualfile through the same path as the
//! command line (`launch_targets::parse`); it never deletes, runs or changes anything.
//!
//! The name is requested without `ReplaceExisting` and with `DoNotQueue`, so a running Nautilus,
//! Dolphin or Thunar is never displaced. When the name is taken or there is no session bus,
//! Dualfile runs normally and only writes a line to the log. The service answers only while
//! Dualfile is running (no D-Bus activation file is installed).
use tauri::{plugin::TauriPlugin, Manager, Wry};
use zbus::blocking::Connection;

const NAME: &str = "org.freedesktop.FileManager1";
const PATH: &str = "/org/freedesktop/FileManager1";
/// More entries than this are not even looked at (the launch parser opens at most 20).
const MAX_URIS: usize = 100;

/// URIs from the bus become the argument list of a command line start. Only `file:` URIs are
/// kept: other schemes are ignored by the parser anyway, and a plain string without a scheme
/// must not be read as a path relative to some folder. Option-like entries cannot get through
/// because every kept entry starts with `file:`.
fn uris_to_args(uris: &[String]) -> Vec<String> {
    uris.iter()
        .filter(|uri| {
            uri.get(..5)
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"))
        })
        .take(MAX_URIS)
        .cloned()
        .collect()
}

struct FileManager(tauri::AppHandle);

impl FileManager {
    fn open(&self, uris: &[String]) {
        // `/` as the working folder: absolute `file:` URIs do not depend on it. An empty list
        // changes nothing but still brings the window to the front.
        crate::handle_launch(&self.0, uris_to_args(uris), "/");
    }
}

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    // A folder URI opens that folder; a file URI opens its folder with the file selected
    // (the same rule as on the command line), for all three methods.
    fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
        self.open(&uris);
    }
    fn show_items(&self, uris: Vec<String>, _startup_id: String) {
        self.open(&uris);
    }
    // No properties dialog: show the item like `ShowItems`.
    fn show_item_properties(&self, uris: Vec<String>, _startup_id: String) {
        self.open(&uris);
    }
}

/// Holds the bus connection for the lifetime of the app. A resource (not managed state) is
/// dropped by cleanup_before_exit, which releases the name.
struct FileManagerLock(Connection);
impl tauri::Resource for FileManagerLock {}
impl Drop for FileManagerLock {
    fn drop(&mut self) {
        let _ = self.0.release_name(NAME);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Claim {
    Owned,
    /// Another program (usually a file manager) owns the name: leave it alone.
    Taken,
    Failed(String),
}

fn interpret_claim(result: zbus::Result<()>) -> Claim {
    match result {
        Ok(()) => Claim::Owned,
        Err(zbus::Error::NameTaken) => Claim::Taken,
        Err(e) => Claim::Failed(e.to_string()),
    }
}

fn claim(connection: &Connection, name: &str) -> Claim {
    interpret_claim(
        connection
            .request_name_with_flags(name, zbus::fdo::RequestNameFlags::DoNotQueue.into())
            .map(|_| ()),
    )
}

pub fn plugin() -> TauriPlugin<Wry> {
    tauri::plugin::Builder::new("filemanager1")
        .setup(|app, _| {
            let handle = app.clone();
            // zbus is built for Tokio and its blocking API must not run on the GUI thread or on
            // an async worker: the service starts on the blocking pool and setup does not wait.
            tauri::async_runtime::spawn_blocking(move || {
                let connection = match Connection::session() {
                    Ok(connection) => connection,
                    Err(e) => {
                        log::info!("FileManager1: no session bus, service not offered: {e}");
                        return;
                    }
                };
                if let Err(e) = connection
                    .object_server()
                    .at(PATH, FileManager(handle.clone()))
                {
                    log::warn!("FileManager1: could not register the object: {e}");
                    return;
                }
                match claim(&connection, NAME) {
                    Claim::Owned => {
                        log::info!("FileManager1: service offered ({NAME}).");
                        handle.resources_table().add(FileManagerLock(connection));
                    }
                    Claim::Taken => {
                        log::info!("FileManager1: {NAME} is owned by another program, not offered.")
                    }
                    Claim::Failed(e) => log::warn!("FileManager1: could not claim {NAME}: {e}"),
                }
            });
            Ok(())
        })
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launch_targets::{parse, LaunchTarget};
    use std::{fs, path::Path};

    fn uri(path: &Path) -> String {
        format!("file://{}", path.to_str().unwrap())
    }
    fn open(uris: &[String]) -> crate::launch_targets::LaunchBatch {
        parse(uris_to_args(uris), Path::new("/"))
    }

    #[test]
    fn folder_uri_opens_the_folder() {
        let root = fs::canonicalize(tempfile::tempdir().unwrap().keep()).unwrap();
        let r = open(&[uri(&root)]);
        assert_eq!(
            r.targets,
            vec![LaunchTarget {
                dir: root.to_str().unwrap().into(),
                select: None
            }]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_uri_opens_parent_and_selects_even_for_show_folders() {
        let root = fs::canonicalize(tempfile::tempdir().unwrap().keep()).unwrap();
        fs::write(root.join("a b.txt"), "x").unwrap();
        let r = open(&[format!("file://{}/a%20b.txt", root.to_str().unwrap())]);
        assert_eq!(
            r.targets,
            vec![LaunchTarget {
                dir: root.to_str().unwrap().into(),
                select: Some("a b.txt".into())
            }]
        );
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn foreign_schemes_plain_paths_and_options_are_ignored() {
        let uris: Vec<String> = [
            "trash:///x",
            "smb://h/s",
            "http://e/",
            "/tmp",
            "relative",
            "--minimized",
            "-x",
            "",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert!(uris_to_args(&uris).is_empty());
        let r = open(&uris);
        assert!(r.is_empty());
    }

    #[test]
    fn empty_list_does_nothing() {
        assert!(uris_to_args(&[]).is_empty());
        assert!(open(&[]).is_empty());
    }

    #[test]
    fn remote_host_is_skipped_not_opened() {
        let r = open(&["file://evil.example/etc".to_string()]);
        assert!(r.targets.is_empty());
        assert_eq!(r.skipped, 1);
    }

    #[test]
    fn at_most_twenty_targets() {
        let root = fs::canonicalize(tempfile::tempdir().unwrap().keep()).unwrap();
        let uris: Vec<String> = (0..30)
            .map(|i| {
                let d = root.join(format!("d{i}"));
                fs::create_dir(&d).unwrap();
                uri(&d)
            })
            .collect();
        let r = open(&uris);
        assert_eq!(r.targets.len(), crate::launch_targets::MAX_TARGETS);
        assert_eq!(r.skipped, 10);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn control_characters_and_overlong_uris_are_skipped() {
        let long = format!("file:///{}", "a".repeat(5000));
        let r = open(&["file:///tmp/a%0Ab".to_string(), long]);
        assert!(r.targets.is_empty());
        assert_eq!(r.skipped, 2);
    }

    #[test]
    fn taken_name_is_no_error_and_nothing_is_displaced() {
        assert_eq!(interpret_claim(Ok(())), Claim::Owned);
        assert_eq!(interpret_claim(Err(zbus::Error::NameTaken)), Claim::Taken);
        assert!(matches!(
            interpret_claim(Err(zbus::Error::Failure("x".into()))),
            Claim::Failed(_)
        ));
    }

    const TEST_NAME: &str = "org.dualfile.Test.FileManager1Claim";

    /// Needs a session bus (run under `dbus-run-session`); without one the test does nothing.
    #[test]
    fn real_bus_second_claim_does_not_displace_the_first() {
        if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
            return;
        }
        let outcome = tauri::async_runtime::block_on(tauri::async_runtime::spawn_blocking(|| {
            let first = Connection::session().unwrap();
            let second = Connection::session().unwrap();
            let a = claim(&first, TEST_NAME);
            let b = claim(&second, TEST_NAME);
            let c = claim(&first, TEST_NAME); // the owner asking again keeps it
            (a, b, c)
        }))
        .unwrap();
        assert_eq!(outcome, (Claim::Owned, Claim::Taken, Claim::Owned));
    }
}
