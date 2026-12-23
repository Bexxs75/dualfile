//! Starting an executable file of the listing (#159): what counts as a program, and the start.
//! No shell is involved and nothing but the file itself is passed on.
use crate::external_tool::{spawn_detached, tool_env_of_process};
use crate::helpers::is_executable_file;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

#[derive(Clone, Copy, Debug, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ProgramKind {
    Binary,
    Script,
}

#[derive(Clone, Debug, serde::Serialize, PartialEq, Eq)]
pub struct Program {
    pub kind: ProgramKind,
    /// Stands for exactly this file with this content; opaque to the UI.
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// Not the file that was checked any more, or no program any more.
    Changed,
    /// The file is there, but the interpreter or loader it names is not.
    Interpreter,
    /// Not a program for this system.
    Format,
    Start(String),
    /// Ended with an error right after the start.
    Ended(String),
}

/// How long a start is watched: long enough to notice a program that fails at once (an AppImage
/// without FUSE, for example).
const GRACE: Duration = Duration::from_millis(1000);

/// Menu entries and libraries carry the permission, too, but are not started. A menu entry may
/// even name an interpreter (`#!/usr/bin/env xdg-open`).
fn excluded(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_ascii_lowercase();
    name.ends_with(".desktop") || name.ends_with(".so") || name.contains(".so.")
}

fn kind_of(head: &[u8]) -> Option<ProgramKind> {
    if let Some(line) = head.strip_prefix(b"#!") {
        // The kernel would look up a relative interpreter in the opened folder.
        let interpreter = line.iter().find(|b| !matches!(b, b' ' | b'\t'));
        return (interpreter == Some(&b'/')).then_some(ProgramKind::Script);
    }
    if !head.starts_with(b"\x7fELF") || head.len() < 18 {
        return None;
    }
    // e_type in the byte order of the file: ET_EXEC or ET_DYN (position-independent programs).
    let kind = if head[5] == 2 {
        u16::from_be_bytes([head[16], head[17]])
    } else {
        u16::from_le_bytes([head[16], head[17]])
    };
    matches!(kind, 2 | 3).then_some(ProgramKind::Binary)
}

/// The program at `path` (links followed), or `None` if the file is to be opened normally. The
/// permission alone says nothing on FAT, NTFS or SMB, so the content has to match as well.
pub fn check(path: &Path) -> Option<Program> {
    inspect(path).map(|(program, _)| program)
}

/// `check` together with the real path of the file that was looked at.
fn inspect(path: &Path) -> Option<(Program, PathBuf)> {
    let real = path.canonicalize().ok()?;
    if excluded(path) || excluded(&real) || !is_executable_file(&real) {
        return None;
    }
    // Opens without following links or waiting for a pipe.
    let file = crate::scan_fs::open_file(&real).ok()?;
    let meta = file.metadata().ok()?;
    let mut head = Vec::new();
    file.take(256).read_to_end(&mut head).ok()?;
    let program = Program {
        kind: kind_of(&head)?,
        token: format!(
            "{}:{}:{}:{}.{}:{}.{}:{:o}",
            meta.dev(),
            meta.ino(),
            meta.size(),
            meta.mtime(),
            meta.mtime_nsec(),
            meta.ctime(),
            meta.ctime_nsec(),
            meta.mode()
        ),
    };
    Some((program, real))
}

/// Starts the program `check` returned `token` for, in its folder and without arguments. It runs
/// on its own; only its first moment is watched.
///
/// The real path is started, so a link cannot lead elsewhere any more. The kernel still opens
/// that path once more right after this last check. Starting the open descriptor instead would
/// not help scripts, whose interpreter needs a path, and would break programs handled by a
/// binfmt interpreter (AppImageLauncher, qemu), which only gets `/proc/self/fd/N`.
pub fn run(path: &Path, token: &str) -> Result<(), RunError> {
    let (_, real) = inspect(path)
        .filter(|(program, _)| program.token == token)
        .ok_or(RunError::Changed)?;
    let mut command = Command::new(real);
    command.arg0(path);
    tool_env_of_process().apply(&mut command);
    command.current_dir(path.parent().unwrap_or(Path::new("/")));
    let ended = spawn_detached(command).map_err(|error| match error.raw_os_error() {
        Some(libc::ENOENT) if path.exists() => RunError::Interpreter,
        Some(libc::ENOENT) => RunError::Changed,
        Some(libc::ENOEXEC) => RunError::Format,
        _ => RunError::Start(error.to_string()),
    })?;
    match ended.recv_timeout(GRACE) {
        Ok(status) if !status.success() => Err(RunError::Ended(match status.code() {
            Some(code) => format!("Code {code}"),
            None => format!("Signal {}", status.signal().unwrap_or_default()),
        })),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::time::Instant;

    /// Written by a child: a parallel test forking here would inherit our writable descriptor,
    /// and starting the file would then fail with ETXTBSY.
    fn file(dir: &Path, name: &str, mode: &str, body: &str) -> PathBuf {
        let path = dir.join(name);
        let status = Command::new("/bin/sh")
            .args([
                "-c",
                "printf '%b' \"$2\" > \"$1\" && chmod \"$3\" \"$1\"",
                "sh",
            ])
            .arg(&path)
            .args([body, mode])
            .status()
            .unwrap();
        assert!(status.success());
        path
    }
    fn elf(kind: &str) -> String {
        format!("\\0177ELF\\02\\01\\01\\0\\0\\0\\0\\0\\0\\0\\0\\0{kind}\\0\\0076\\0")
    }
    fn wait_for(path: &Path) -> String {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            match std::fs::read_to_string(path) {
                Ok(text) if text.ends_with("end\n") => return text,
                _ => assert!(Instant::now() < end, "{} missing", path.display()),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn run_now(path: &Path) -> Result<(), RunError> {
        run(path, &check(path).expect("a program").token)
    }

    #[test]
    fn only_executable_binaries_and_scripts_are_programs() {
        let dir = tempfile::tempdir().unwrap();
        let kind = |name: &str, mode: &str, body: &str| {
            check(&file(dir.path(), name, mode, body)).map(|p| p.kind)
        };
        let (exec, dynamic, object) = (elf("\\02"), elf("\\03"), elf("\\01"));
        use ProgramKind::*;
        assert_eq!(kind("tool", "755", &exec), Some(Binary));
        assert_eq!(kind("App.AppImage", "755", &dynamic), Some(Binary));
        assert_eq!(kind("script.sh", "755", "#!/bin/sh\\n"), Some(Script));
        assert_eq!(
            kind("env", "755", "#! /usr/bin/env python3\\n"),
            Some(Script)
        );
        // Without the permission nothing changes.
        assert_eq!(kind("tool-644", "644", &exec), None);
        assert_eq!(kind("script-644", "644", "#!/bin/sh\\n"), None);
        // On FAT, NTFS and SMB every file carries the permission: the content decides.
        assert_eq!(kind("notes.txt", "777", "echo hello\\n"), None);
        assert_eq!(kind("paper.pdf", "777", "%PDF-1.7\\n"), None);
        assert_eq!(kind("setup.exe", "777", "MZ\\0\\0"), None);
        assert_eq!(kind("list.txt", "777", "#!important\\n"), None);
        assert_eq!(kind("relative", "777", "#!sh\\n"), None);
        assert_eq!(kind("empty", "777", ""), None);
        assert_eq!(kind("short", "777", "\\0177ELF"), None);
        // Libraries, object files and menu entries are not started.
        assert_eq!(kind("libx.so", "755", &dynamic), None);
        assert_eq!(kind("libx.so.1.2", "755", &dynamic), None);
        assert_eq!(kind("x.o", "755", &object), None);
        let entry = "#!/usr/bin/env xdg-open\\n[Desktop Entry]\\nExec=touch x\\n";
        assert_eq!(kind("app.desktop", "755", entry), None);
        std::os::unix::fs::symlink("app.desktop", dir.path().join("app")).unwrap();
        assert_eq!(check(&dir.path().join("app")), None);

        assert_eq!(check(dir.path()), None);
        assert_eq!(check(&dir.path().join("missing")), None);
        // Opening a pipe would wait for a writer.
        let pipe = dir.path().join("pipe");
        assert!(Command::new("mkfifo")
            .args(["-m", "777"])
            .arg(&pipe)
            .status()
            .unwrap()
            .success());
        assert_eq!(check(&pipe), None);
        std::os::unix::fs::symlink("script.sh", dir.path().join("link")).unwrap();
        assert_eq!(check(&dir.path().join("link")).unwrap().kind, Script);
    }

    #[test]
    fn a_program_starts_in_its_folder_without_arguments_and_leaves_no_zombie() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["-rf", "a $(touch pwned); b 'c' \"d\"", "ü\n%f *"] {
            let _ = std::fs::remove_file(dir.path().join("out"));
            let path = file(
                dir.path(),
                name,
                "755",
                "#!/bin/sh\\nprintf '%s\\\\n' \"$0\" \"$#\" \"$(pwd -P)\" \"$$\" end > out.tmp\\nmv out.tmp out\\n",
            );
            run_now(&path).unwrap();
            let text = wait_for(&dir.path().join("out"));
            let rest = text.strip_prefix(path.to_str().unwrap()).unwrap();
            let lines: Vec<_> = rest.trim_start_matches('\n').lines().collect();
            let real = dir.path().canonicalize().unwrap();
            assert_eq!(lines[..2], ["0", real.to_str().unwrap()]);
            assert!(!dir.path().join("pwned").exists());
            let end = Instant::now() + Duration::from_secs(10);
            while Path::new(&format!("/proc/{}", lines[2])).exists() {
                assert!(Instant::now() < end, "not reaped");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    #[test]
    fn a_file_replaced_or_changed_after_the_question_is_not_started() {
        let dir = tempfile::tempdir().unwrap();
        let body = "#!/bin/sh\\ntouch good\\n";
        let bad = "#!/bin/sh\\ntouch evil\\n";
        let path = file(dir.path(), "tool", "755", body);
        let asked = check(&path).unwrap().token;
        // Same name, size and time, but another file.
        let other = file(dir.path(), "other", "755", bad);
        Command::new("touch")
            .arg("-r")
            .args([&path, &other])
            .status()
            .unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert_eq!(run(&path, &asked), Err(RunError::Changed));

        // Written into the same file, time put back.
        let path = file(dir.path(), "tool2", "755", body);
        let asked = check(&path).unwrap().token;
        std::thread::sleep(Duration::from_millis(30));
        let old = std::fs::metadata(&path).unwrap().modified().unwrap();
        file(dir.path(), "tool2", "755", bad);
        std::fs::File::options()
            .append(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert_eq!(run(&path, &asked), Err(RunError::Changed));

        // A link that points elsewhere now.
        let link = dir.path().join("link");
        let good = file(dir.path(), "good.sh", "755", body);
        std::os::unix::fs::symlink(&good, &link).unwrap();
        let asked = check(&link).unwrap().token;
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(run(&link, &asked), Err(RunError::Changed));

        // The permission was taken away, or the file is gone.
        let asked = check(&good).unwrap().token;
        std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(run(&good, &asked), Err(RunError::Changed));
        std::fs::remove_file(&good).unwrap();
        assert_eq!(run(&good, &asked), Err(RunError::Changed));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!dir.path().join("evil").exists() && !dir.path().join("good").exists());
    }

    #[test]
    fn the_checked_target_of_a_link_starts_even_if_the_link_depends_on_the_folder() {
        // `/proc/self/cwd` means another folder once the program has changed into its own.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let good = file(&root, "tool", "755", "#!/bin/sh\\necho end > good\\n");
        let cwd = std::env::current_dir().unwrap().canonicalize().unwrap();
        let depth = cwd.components().count() - 1;
        let from_root = good.strip_prefix("/").unwrap();
        // Seen from `folder`, as many levels up as from here lead to `root` instead of `/`.
        let folder = root.join("s/".repeat(depth));
        let decoy = root.join(from_root);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(decoy.parent().unwrap()).unwrap();
        file(
            decoy.parent().unwrap(),
            "tool",
            "755",
            "#!/bin/sh\\necho end > evil\\n",
        );
        let target = Path::new("/proc/self/cwd")
            .join("../".repeat(depth))
            .join(from_root);
        let link = folder.join("link");
        std::os::unix::fs::symlink(target, &link).unwrap();
        run_now(&link).unwrap();
        assert!(!folder.join("evil").exists());
        wait_for(&folder.join("good"));
    }

    #[test]
    fn a_broken_binary_is_an_error_and_never_handed_to_a_shell() {
        let dir = tempfile::tempdir().unwrap();
        let body = format!("{}\\ntouch pwned\\n", elf("\\02"));
        let path = file(dir.path(), "broken", "755", &body);
        assert_eq!(run_now(&path), Err(RunError::Format));
        std::thread::sleep(Duration::from_millis(100));
        assert!(!dir.path().join("pwned").exists());
    }

    #[test]
    fn a_failed_start_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let missing = file(dir.path(), "missing", "755", "#!/nowhere/python\\n");
        assert_eq!(run_now(&missing), Err(RunError::Interpreter));
        let fails = file(dir.path(), "fails", "755", "#!/bin/sh\\nexit 127\\n");
        assert_eq!(run_now(&fails), Err(RunError::Ended("Code 127".into())));
        let killed = file(dir.path(), "killed", "755", "#!/bin/sh\\nkill -9 $$\\n");
        assert_eq!(run_now(&killed), Err(RunError::Ended("Signal 9".into())));
        let fine = file(dir.path(), "fine", "755", "#!/bin/sh\\nexit 0\\n");
        assert_eq!(run_now(&fine), Ok(()));
    }

    #[test]
    fn a_program_that_keeps_running_does_not_hold_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let path = file(
            dir.path(),
            "long",
            "755",
            "#!/bin/sh\\necho noise >&2\\nsleep 3\\necho end > done\\n",
        );
        let began = Instant::now();
        run_now(&path).unwrap();
        assert!(began.elapsed() < Duration::from_millis(2500));
        assert_eq!(wait_for(&dir.path().join("done")), "end\n");
    }
}
