//! Folders and files other programs hand to Dualfile (`xdg-open <folder>`, "Show in folder").
//!
//! Arguments come from arbitrary programs and are untrusted: only local paths are accepted,
//! nothing is executed, and the only file system access is a read-only `metadata` check.
//! `parse` is a pure function over the arguments so it can be tested without a window.
use serde::Serialize;
use std::{
    ffi::OsString,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

/// At most this many targets are opened per launch (the rest only count as skipped).
pub const MAX_TARGETS: usize = 20;
/// Longer arguments are ignored (PATH_MAX on Linux is 4096).
const MAX_LEN: usize = 4096;
/// Percent-encoded paths may use three bytes per path byte, plus URI authority.
pub(crate) const MAX_ARG_LEN: usize = 3 * MAX_LEN + 32;
/// Name of the event that tells the web view that the queue holds new targets.
pub const OPEN_TARGETS_EVENT: &str = "open-targets";

/// One folder to show; for a file argument `select` names the file inside its folder.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LaunchTarget {
    pub dir: String,
    pub select: Option<String>,
}

/// `skipped` counts arguments that looked like targets but could not be opened.
#[derive(Serialize, Default, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LaunchBatch {
    pub targets: Vec<LaunchTarget>,
    pub skipped: usize,
}

impl LaunchBatch {
    pub fn is_empty(&self) -> bool {
        self.targets.is_empty() && self.skipped == 0
    }
}

/// Targets waiting for the web view. The first launch stores them before the UI exists; a
/// running instance stores them and emits `OPEN_TARGETS_EVENT`. The UI takes them once.
#[derive(Default)]
pub struct LaunchQueue(Mutex<LaunchBatch>);

impl LaunchQueue {
    pub fn push(&self, batch: LaunchBatch) {
        let mut queue = self.0.lock().unwrap_or_else(|e| e.into_inner());
        for target in batch.targets {
            if queue.targets.len() < MAX_TARGETS {
                queue.targets.push(target);
            } else {
                queue.skipped += 1;
            }
        }
        queue.skipped += batch.skipped;
    }
    pub fn take(&self) -> LaunchBatch {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[tauri::command]
pub fn take_launch_targets(queue: tauri::State<'_, LaunchQueue>) -> LaunchBatch {
    queue.take()
}

/// `args` are the arguments after the program name. `cwd` is the working directory of the
/// calling process and resolves relative paths.
pub fn parse<I, A>(args: I, cwd: &Path) -> LaunchBatch
where
    I: IntoIterator<Item = A>,
    A: Into<OsString>,
{
    let mut batch = LaunchBatch::default();
    let mut options_done = false;
    let mut seen = 0usize;
    for arg in args {
        let arg: OsString = arg.into();
        if arg.len() > MAX_ARG_LEN {
            batch.skipped += 1;
            continue;
        }
        if !options_done {
            if arg == "--" {
                options_done = true;
                continue;
            }
            if arg.to_string_lossy().starts_with('-') {
                continue; // `--minimized` and any other option
            }
        }
        if arg.is_empty() {
            continue;
        }
        seen += 1;
        if seen > MAX_TARGETS {
            batch.skipped += 1;
            continue;
        }
        match to_path(&arg, cwd) {
            Resolved::Ignore => {}
            Resolved::Invalid => batch.skipped += 1,
            Resolved::Path(path) => match classify(&path) {
                Some(target) => {
                    if !batch.targets.contains(&target) {
                        batch.targets.push(target);
                    }
                }
                None => batch.skipped += 1,
            },
        }
    }
    batch
}

enum Resolved {
    /// Another scheme (`trash:`, `smb:`, `http:` ...): not ours to open, not an error either.
    Ignore,
    Invalid,
    Path(PathBuf),
}

fn to_path(arg: &OsString, cwd: &Path) -> Resolved {
    if arg.len() > MAX_ARG_LEN {
        return Resolved::Invalid;
    }
    let text = arg.to_string_lossy();
    let raw = match scheme_of(&text) {
        Some(s) if s.eq_ignore_ascii_case("file") => match file_uri_path(&text[s.len() + 1..]) {
            Some(raw) => raw,
            None => return Resolved::Invalid,
        },
        Some(_) => return Resolved::Ignore,
        None => arg.clone(),
    };
    let lossy = raw.to_string_lossy();
    if raw.len() > MAX_LEN || lossy.chars().any(char::is_control) {
        return Resolved::Invalid;
    }
    let path = PathBuf::from(&raw);
    let absolute = if path.is_absolute() {
        path
    } else if cwd.is_absolute() {
        cwd.join(path)
    } else {
        return Resolved::Invalid;
    };
    Resolved::Path(normalize(&absolute))
}

/// The scheme of `scheme:rest` when the argument is a URI and not a relative path such as
/// `notes:2024`. A URI has `//` or `/` right after the colon, or is one of a few known
/// schemes without a slash.
fn scheme_of(text: &str) -> Option<&str> {
    let colon = text.find(':')?;
    let scheme = &text[..colon];
    let valid = scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
    if !valid {
        return None;
    }
    let rest = &text[colon + 1..];
    let known = [
        "file",
        "trash",
        "mailto",
        "data",
        "javascript",
        "recent",
        "computer",
    ]
    .iter()
    .any(|k| scheme.eq_ignore_ascii_case(k));
    (rest.starts_with('/') || known).then_some(scheme)
}

/// The path of a `file:` URI (text after `file:`): host empty or `localhost`, percent-decoded.
fn file_uri_path(rest: &str) -> Option<OsString> {
    let path = match rest.strip_prefix("//") {
        Some(after) => {
            let slash = after.find('/')?;
            let host = &after[..slash];
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            &after[slash..]
        }
        None => rest,
    };
    // A query or fragment is not part of a file name in a URI.
    let path = path.split(['?', '#']).next().unwrap_or("");
    if !path.starts_with('/') {
        return None;
    }
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    #[cfg(unix)]
    {
        Some(std::os::unix::ffi::OsStringExt::from_vec(out))
    }
    #[cfg(not(unix))]
    {
        String::from_utf8(out).ok().map(OsString::from)
    }
}

/// Resolves `.` and `..` without touching the file system (symlinks stay as the caller wrote them).
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Folder: show it. Anything else that exists: show its folder and select it. Else `None`.
fn classify(path: &Path) -> Option<LaunchTarget> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.is_dir() {
        return Some(LaunchTarget {
            dir: path.to_str()?.to_owned(),
            select: None,
        });
    }
    let parent = path.parent()?;
    let name = path.file_name()?;
    Some(LaunchTarget {
        dir: parent.to_str()?.to_owned(),
        select: Some(name.to_string_lossy().into_owned()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(args: &[&str], cwd: &Path) -> LaunchBatch {
        parse(args.iter().map(|a| OsString::from(*a)), cwd)
    }
    fn s(p: &Path) -> String {
        p.to_str().unwrap().to_owned()
    }
    fn dir_target(p: &Path) -> LaunchTarget {
        LaunchTarget {
            dir: s(p),
            select: None,
        }
    }

    #[test]
    fn absolute_and_relative_folders() {
        let root = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(root.path()).unwrap();
        fs::create_dir_all(root.join("a/b")).unwrap();
        let r = run(&[&s(&root.join("a"))], Path::new("/"));
        assert_eq!(r.targets, vec![dir_target(&root.join("a"))]);
        let r = run(&["b", "./b/../b", "../a/b"], &root.join("a"));
        assert_eq!(r.targets, vec![dir_target(&root.join("a/b"))]); // duplicates collapse
        assert_eq!(r.skipped, 0);
    }

    #[test]
    fn a_file_opens_its_folder_and_selects_it() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("bild.png"), b"x").unwrap();
        let r = run(&[&s(&root.path().join("bild.png"))], Path::new("/"));
        assert_eq!(
            r.targets,
            vec![LaunchTarget {
                dir: s(root.path()),
                select: Some("bild.png".into())
            }]
        );
    }

    #[test]
    fn file_uris_are_decoded_and_only_local_hosts_work() {
        let root = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(root.path()).unwrap();
        let odd = root.join("Mein Ordner äöü");
        fs::create_dir(&odd).unwrap();
        let uri = format!(
            "file://{}/Mein%20Ordner%20%C3%A4%C3%B6%C3%BC",
            root.display()
        );
        assert_eq!(run(&[&uri], Path::new("/")).targets, vec![dir_target(&odd)]);
        let uri = format!(
            "FILE://localhost{}/Mein%20Ordner%20%C3%A4%C3%B6%C3%BC/",
            root.display()
        );
        assert_eq!(run(&[&uri], Path::new("/")).targets, vec![dir_target(&odd)]);
        let uri = format!("file:{}", root.display());
        assert_eq!(
            run(&[&uri], Path::new("/")).targets,
            vec![dir_target(&root)]
        );
        let uri = format!("file://{}?x=1#frag", root.display());
        assert_eq!(
            run(&[&uri], Path::new("/")).targets,
            vec![dir_target(&root)]
        );
        // Remote host, relative file URI, broken percent escape: refused and counted.
        for bad in [
            "file://server/share/x",
            "file:relative",
            "file:///tmp/%zz",
            "file:///tmp/%4",
        ] {
            let r = run(&[bad], Path::new("/"));
            assert!(r.targets.is_empty() && r.skipped == 1, "{bad}: {r:?}");
        }
    }

    #[test]
    fn other_schemes_and_options_are_ignored() {
        let root = tempfile::tempdir().unwrap();
        let args = [
            "--minimized",
            "-x",
            "trash:///",
            "trash:",
            "smb://server/share",
            "http://example.com/",
            "sftp://host/home",
            "mailto:a@b.c",
        ];
        let r = run(&args, root.path());
        assert_eq!(r, LaunchBatch::default());
        // `--` ends the options: what follows is a path even if it starts with a dash.
        fs::create_dir(root.path().join("--odd")).unwrap();
        let r = run(&["--minimized", "--", "--odd"], root.path());
        assert_eq!(r.targets, vec![dir_target(&root.path().join("--odd"))]);
        // A relative folder whose name merely contains a colon is a path.
        fs::create_dir(root.path().join("notes:2024")).unwrap();
        let r = run(&["notes:2024"], root.path());
        assert_eq!(r.targets, vec![dir_target(&root.path().join("notes:2024"))]);
    }

    #[test]
    fn empty_input_and_empty_arguments() {
        assert_eq!(run(&[], Path::new("/")), LaunchBatch::default());
        assert_eq!(run(&[""], Path::new("/")), LaunchBatch::default());
        assert!(LaunchBatch::default().is_empty());
    }

    #[test]
    fn control_characters_and_overlong_paths_are_refused() {
        let root = tempfile::tempdir().unwrap();
        let nl = format!("{}\nx", root.path().display());
        let nul = format!("{}\0x", root.path().display());
        let long = format!("/{}", "a/".repeat(MAX_LEN));
        let uri_nl = format!("file://{}%0Ax", root.path().display());
        for bad in [nl, nul, long, uri_nl] {
            let r = run(&[bad.as_str()], Path::new("/"));
            assert!(r.targets.is_empty() && r.skipped == 1, "{r:?}");
        }
    }

    #[test]
    fn a_missing_path_is_counted_and_valid_ones_still_open() {
        let root = tempfile::tempdir().unwrap();
        let r = run(
            &[&s(&root.path().join("gibt-es-nicht")), &s(root.path())],
            Path::new("/"),
        );
        assert_eq!(r.targets, vec![dir_target(root.path())]);
        assert_eq!(r.skipped, 1);
        // A relative path needs an absolute working directory.
        assert_eq!(run(&["x"], Path::new("rel")).skipped, 1);
    }

    #[test]
    fn at_most_twenty_targets() {
        let root = tempfile::tempdir().unwrap();
        let names: Vec<String> = (0..25).map(|i| format!("d{i:02}")).collect();
        for n in &names {
            fs::create_dir(root.path().join(n)).unwrap();
        }
        let args: Vec<&str> = names.iter().map(String::as_str).collect();
        let r = run(&args, root.path());
        assert_eq!(r.targets.len(), MAX_TARGETS);
        assert_eq!(r.skipped, 5);
    }

    #[test]
    fn the_queue_hands_targets_over_once_and_caps_its_size() {
        let queue = LaunchQueue::default();
        let t = |n: usize| LaunchTarget {
            dir: format!("/d{n}"),
            select: None,
        };
        queue.push(LaunchBatch {
            targets: (0..15).map(t).collect(),
            skipped: 1,
        });
        queue.push(LaunchBatch {
            targets: (15..30).map(t).collect(),
            skipped: 0,
        });
        let first = queue.take();
        assert_eq!(first.targets.len(), MAX_TARGETS);
        assert_eq!(first.skipped, 1 + 10);
        assert!(queue.take().is_empty());
    }
}
