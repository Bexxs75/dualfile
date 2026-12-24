//! Starting an executable file of the listing (#159): what counts as a program, and the start.
//! No shell is involved and nothing but the file itself is passed on.
use crate::external_tool::{spawn_detached, tool_env_of_process};
use crate::helpers::is_executable_file;
use std::fs::{File, Metadata, Permissions};
use std::io::Read;
use std::os::unix::fs::{FileExt, MetadataExt, PermissionsExt};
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
    /// Whether the file may be started as it is; otherwise the user has to agree to the change.
    pub executable: bool,
    /// Stands for exactly this file with this content; opaque to the UI.
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError {
    /// Not the file that was checked any more, or no program any more.
    Changed,
    /// The permission is missing and nobody agreed to add it.
    NotExecutable,
    /// The permission could not be added (another owner, or a file system without it).
    Permission(String),
    /// The drive does not allow starting programs (`noexec`).
    Drive,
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

/// Whether a file of this name is a menu entry. Desktops start such a file instead of showing it.
pub fn launcher_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".desktop")
}

/// Whether `path` or what it links to is a menu entry. Handed to `xdg-open`, its command may run
/// without a question (#162).
pub fn is_launcher(path: &Path) -> bool {
    let named = |path: &Path| {
        path.file_name()
            .is_some_and(|name| launcher_name(&name.to_string_lossy()))
    };
    named(path) || std::fs::canonicalize(path).is_ok_and(|target| named(&target))
}

/// Menu entries and libraries carry the permission, too, but are not started. A menu entry may
/// even name an interpreter (`#!/usr/bin/env xdg-open`).
fn excluded(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_ascii_lowercase();
    launcher_name(&name) || name.ends_with(".so") || name.contains(".so.")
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

/// Whether an ELF file without the permission says itself that it is a program: an AppImage, a
/// file with a fixed address or a loader, or a static position-independent program. Everything
/// else of that type is a library or a plugin.
fn declares_program(file: &File, head: &[u8]) -> bool {
    if matches!(head.get(8..11), Some(b"AI\x01" | b"AI\x02")) {
        return true;
    }
    if head[16..18] == [2, 0] || head[16..18] == [0, 2] {
        return true;
    }
    // From here on only what runs on our systems: 64 bit, little endian.
    if head.len() < 64 || head[4..6] != [2, 1] {
        return false;
    }
    let number = |bytes: &[u8]| {
        bytes
            .iter()
            .rev()
            .fold(0u64, |value, byte| value << 8 | u64::from(*byte))
    };
    let read = |at: u64, size: usize| {
        let mut data = vec![0; size];
        file.read_exact_at(&mut data, at).ok().map(|()| data)
    };
    let table = number(&head[32..40]);
    let (size, count) = (number(&head[54..56]), number(&head[56..58]));
    (0..count.min(128)).any(|index| {
        let entry = table.checked_add(index * size);
        let Some(entry) = entry.and_then(|at| read(at, 56)) else {
            return false;
        };
        match number(&entry[..4]) {
            // PT_INTERP
            3 => true,
            // PT_DYNAMIC with DT_FLAGS_1 and DF_1_PIE
            2 => read(
                number(&entry[8..16]),
                number(&entry[32..40]).min(1 << 16) as usize,
            )
            .is_some_and(|dynamic| {
                dynamic.as_chunks::<16>().0.iter().any(|pair| {
                    number(&pair[..8]) == 0x6fff_fffb && number(&pair[8..]) & 0x0800_0000 != 0
                })
            }),
            _ => false,
        }
    })
}

/// The program at `path` (links followed), or `None` if the file is to be opened normally. The
/// permission alone says nothing on FAT, NTFS or SMB, so the content has to match as well.
/// Binaries are also found without the permission: downloads never have it.
pub fn check(path: &Path) -> Option<Program> {
    inspect(path).map(|found| found.program)
}

/// `check` together with the file that was looked at.
struct Found {
    program: Program,
    real: PathBuf,
    file: File,
    meta: Metadata,
}

fn inspect(path: &Path) -> Option<Found> {
    let real = path.canonicalize().ok()?;
    if excluded(path) || excluded(&real) {
        return None;
    }
    // Opens without following links or waiting for a pipe.
    let file = crate::scan_fs::open_file(&real).ok()?;
    let meta = file.metadata().ok()?;
    let mut head = Vec::new();
    (&file).take(256).read_to_end(&mut head).ok()?;
    let kind = kind_of(&head)?;
    let executable = is_executable_file(&real);
    if !executable && (kind == ProgramKind::Script || !declares_program(&file, &head)) {
        return None;
    }
    let program = Program {
        kind,
        executable,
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
    Some(Found {
        program,
        real,
        file,
        meta,
    })
}

/// Adds the permission for the owner to exactly the file that was looked at, never by its path.
fn make_executable(path: &Path, found: Found) -> Result<Found, RunError> {
    let failed = |error: std::io::Error| RunError::Permission(error.to_string());
    let drive = rustix::fs::fstatvfs(&found.file).map_err(|error| failed(error.into()))?;
    if drive.f_flag.contains(rustix::fs::StatVfsMountFlags::NOEXEC) {
        return Err(RunError::Drive);
    }
    let mode = found.meta.mode() & 0o7777 | 0o100;
    found
        .file
        .set_permissions(Permissions::from_mode(mode))
        .map_err(failed)?;
    // The change itself renews ctime and mode; everything else has to be as before.
    let same = |m: &Metadata| (m.dev(), m.ino(), m.size(), m.mtime(), m.mtime_nsec());
    let now = inspect(path)
        .filter(|now| same(&now.meta) == same(&found.meta))
        .ok_or(RunError::Changed)?;
    if !now.program.executable {
        // Some file systems accept the change without keeping it.
        return Err(failed(std::io::ErrorKind::Unsupported.into()));
    }
    Ok(now)
}

/// Starts the program `check` returned `token` for, in its folder and without arguments. It runs
/// on its own; only its first moment is watched. With `consent` the permission to run it is
/// added first if it is missing.
///
/// The real path is started, so a link cannot lead elsewhere any more. The kernel still opens
/// that path once more right after this last check. Starting the open descriptor instead would
/// not help scripts, whose interpreter needs a path, and would break programs handled by a
/// binfmt interpreter (AppImageLauncher, qemu), which only gets `/proc/self/fd/N`.
pub fn run(path: &Path, token: &str, consent: bool) -> Result<(), RunError> {
    let mut found = inspect(path)
        .filter(|found| found.program.token == token)
        .ok_or(RunError::Changed)?;
    if !found.program.executable {
        if !consent {
            return Err(RunError::NotExecutable);
        }
        found = make_executable(path, found)?;
    }
    let mut command = Command::new(found.real);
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
        run(path, &check(path).expect("a program").token, false)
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
        // Scripts without the permission are documents.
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
        assert_eq!(run(&path, &asked, false), Err(RunError::Changed));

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
        assert_eq!(run(&path, &asked, false), Err(RunError::Changed));

        // A link that points elsewhere now.
        let link = dir.path().join("link");
        let good = file(dir.path(), "good.sh", "755", body);
        std::os::unix::fs::symlink(&good, &link).unwrap();
        let asked = check(&link).unwrap().token;
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert_eq!(run(&link, &asked, false), Err(RunError::Changed));

        // The permission was taken away, or the file is gone.
        let asked = check(&good).unwrap().token;
        std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(run(&good, &asked, false), Err(RunError::Changed));
        std::fs::remove_file(&good).unwrap();
        assert_eq!(run(&good, &asked, false), Err(RunError::Changed));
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

    /// A copy without the permission; written by a child, see `file`.
    fn plain_copy(dir: &Path, name: &str, source: &Path) -> PathBuf {
        let path = dir.join(name);
        let status = Command::new("/bin/sh")
            .args(["-c", "cat \"$1\" > \"$2\" && chmod 640 \"$2\"", "sh"])
            .args([source, &path])
            .status()
            .unwrap();
        assert!(status.success());
        path
    }
    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().mode() & 0o7777
    }

    #[test]
    fn a_program_without_the_permission_is_recognised_by_its_content() {
        let dir = tempfile::tempdir().unwrap();
        let found = |path: &Path| check(path).map(|p| (p.kind, p.executable));
        let offered = Some((ProgramKind::Binary, false));
        let tool = plain_copy(dir.path(), "tool", Path::new("/bin/true"));
        assert_eq!(found(&tool), offered);
        assert_eq!(
            found(&file(dir.path(), "old", "644", &elf("\\02"))),
            offered
        );
        // Both AppImage types, whatever the name; the runtime may be a static program.
        for (name, version) in [("a.AppImage", "1"), ("b", "2")] {
            let head = elf("\\03").replacen(
                "\\01\\01\\0\\0\\0\\0",
                &format!("\\01\\01\\0AI\\0{version}"),
                1,
            );
            assert_eq!(found(&file(dir.path(), name, "644", &head)), offered);
        }
        // A static, position-independent program names no loader but says what it is.
        let elf64 = |flags: u64| {
            let mut data = vec![0u8; 0x100];
            data[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            data[16] = 3;
            data[32] = 64;
            data[54] = 56;
            data[56] = 1;
            data[64] = 2;
            data[72] = 0x80;
            data[96] = 32;
            data[0x80..0x88].copy_from_slice(&0x6fff_fffb_u64.to_le_bytes());
            data[0x88..0x90].copy_from_slice(&flags.to_le_bytes());
            data
        };
        let pie = dir.path().join("static");
        std::fs::write(&pie, elf64(0x0800_0000)).unwrap();
        assert_eq!(found(&pie), offered);
        // Libraries and plugins, also under a harmless name, and the name alone.
        let plugin = dir.path().join("plugin");
        std::fs::write(&plugin, elf64(0)).unwrap();
        assert_eq!(found(&plugin), None);
        let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
        let library = maps
            .lines()
            .filter_map(|line| line.split_whitespace().last())
            .find(|path| path.contains("libgcc_s"))
            .unwrap();
        let library = Path::new(library);
        assert_eq!(found(&plain_copy(dir.path(), "module", library)), None);
        assert_eq!(found(&plain_copy(dir.path(), "x.so", library)), None);
        let fake = file(dir.path(), "fake.AppImage", "644", "just text\\n");
        assert_eq!(found(&fake), None);
        // Nothing of this changed a file.
        assert_eq!(mode(&tool), 0o640);
    }

    #[test]
    fn the_permission_is_added_only_after_consent_and_only_for_the_owner() {
        let dir = tempfile::tempdir().unwrap();
        // Ends with 1, which proves that it ran.
        let path = plain_copy(dir.path(), "tool", Path::new("/bin/false"));
        let token = check(&path).unwrap().token;
        assert_eq!(run(&path, &token, false), Err(RunError::NotExecutable));
        assert_eq!(mode(&path), 0o640);
        assert_eq!(
            run(&path, &token, true),
            Err(RunError::Ended("Code 1".into()))
        );
        assert_eq!(mode(&path), 0o740);
        assert!(check(&path).unwrap().executable);
    }

    #[test]
    fn a_file_replaced_after_the_question_keeps_its_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let asked = plain_copy(dir.path(), "asked", Path::new("/bin/true"));
        let other = plain_copy(dir.path(), "other", Path::new("/bin/false"));
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&asked, &link).unwrap();
        let token = check(&link).unwrap().token;
        std::fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink(&other, &link).unwrap();
        assert_eq!(run(&link, &token, true), Err(RunError::Changed));
        std::fs::rename(&other, &asked).unwrap();
        assert_eq!(run(&asked, &token, true), Err(RunError::Changed));
        assert_eq!(mode(&asked), 0o640);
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
