use super::*;
use crate::convert::{FileKindDto, FileKindsDto};
use dualfile_core::{
    filekind::{self, Classified, ContentRead, Location, MountTable},
    vfs::VPath,
};
use std::time::{Duration, Instant};

const DETECT_BUDGET: Duration = Duration::from_millis(1500);

fn validate_names(names: &[String]) -> Result<(), UiError> {
    if names.len() > 200
        || names.iter().any(|name| {
            name.is_empty()
                || name.len() > 255
                || name == "."
                || name == ".."
                || name.contains(['/', '\0'])
        })
    {
        return Err(UiError::new("invalidInput", "Ungültige Dateinamen"));
    }
    Ok(())
}

fn extension_only(reason: &'static str, count: usize) -> FileKindsDto {
    FileKindsDto {
        mode: "extensionOnly",
        reason: Some(reason),
        kinds: (0..count).map(|_| None).collect(),
        budget_exceeded: false,
    }
}

fn detect(
    path: &VPath,
    names: &[String],
    mounts: Option<&MountTable>,
    deadline: Instant,
    mut read: impl FnMut(&Path, Option<&MountTable>, Instant) -> (Classified, ContentRead),
) -> FileKindsDto {
    let count = names.len();
    if path.outer().is_some() {
        return extension_only("archive", count);
    }
    if path.scheme().is_remote() {
        return extension_only("remote", count);
    }
    if !filekind::local_for_content(path, mounts) {
        let reason = if mounts.is_some_and(|table| table.location(path.path()) == Location::Network)
        {
            "network"
        } else {
            "unknown"
        };
        return extension_only(reason, count);
    }
    let mut budget_exceeded = false;
    let kinds = names
        .iter()
        .map(|name| {
            if budget_exceeded || Instant::now() >= deadline {
                budget_exceeded = true;
                return None;
            }
            let (answer, status) = read(&path.path().join(name), mounts, deadline);
            let source = match status {
                ContentRead::Matched(_) | ContentRead::NoSignature => "content",
                ContentRead::Skipped(_) => "extension",
                ContentRead::Budget => {
                    budget_exceeded = true;
                    return None;
                }
                ContentRead::NotRegular | ContentRead::Unreadable => return None,
            };
            Some(FileKindDto {
                kind: answer.kind.id(),
                source,
            })
        })
        .collect();
    FileKindsDto {
        mode: "content",
        reason: None,
        kinds,
        budget_exceeded,
    }
}

impl AppState {
    pub fn check_file_content(
        &self,
        raw: &str,
        cancelled: impl Fn() -> bool,
    ) -> Result<Option<&'static str>, UiError> {
        let path = self.path(raw)?;
        let vfs = self.vfs_for_read(&path)?;
        Ok(filekind::check_content(vfs.as_ref(), &path, cancelled)?.map(|kind| kind.id()))
    }

    pub fn detect_file_kinds(&self, dir: &str, names: &[String]) -> Result<FileKindsDto, UiError> {
        validate_names(names)?;
        let deadline = Instant::now() + DETECT_BUDGET;
        if dir.starts_with("trash:") {
            return Ok(extension_only("trash", names.len()));
        }
        let Ok(path) = self.path(dir) else {
            return Ok(extension_only("unknown", names.len()));
        };
        let mounts = (path.outer().is_none() && !path.scheme().is_remote())
            .then(MountTable::current)
            .flatten();
        Ok(detect(
            &path,
            names,
            mounts.as_ref(),
            deadline,
            filekind::classify_path_with_table,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn unexpected_read(_: &Path, _: Option<&MountTable>, _: Instant) -> (Classified, ContentRead) {
        panic!("this location must never invoke the content reader");
    }

    #[test]
    fn detect_file_kinds_validates_input() {
        for names in [
            vec!["a".into(); 201],
            vec!["a/b".into()],
            vec!["..".into()],
            vec![".".into()],
            vec!["a\0b".into()],
            vec![String::new()],
            vec!["ä".repeat(128)],
        ] {
            let error = validate_names(&names).unwrap_err();
            assert_eq!(error.kind, "invalidInput");
        }
        assert!(validate_names(&vec!["a".repeat(255); 200]).is_ok());
    }

    #[test]
    fn detect_file_kinds_never_touches_files_on_network_or_remote() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("a.ts");
        fs::write(&secret, b"private").unwrap();
        let names = ["a.ts".into()];
        struct Sink;
        impl EventSink for Sink {
            fn emit(&self, _: CoreEventDto) {}
        }
        let app = AppState::new(Arc::new(Sink), dir.path().into(), dir.path().join("config"));
        assert_eq!(
            app.detect_file_kinds("trash:", &names).unwrap().reason,
            Some("trash")
        );
        assert_eq!(
            app.detect_file_kinds("relative", &names).unwrap().reason,
            Some("unknown")
        );
        let path = VPath::local(dir.path()).unwrap();
        for fs in ["nfs", "cifs", "fuse.sshfs"] {
            let table = MountTable::parse(&format!(
                "1 0 0:1 / / rw - ext4 root rw\n2 1 0:2 / {} rw - {fs} server rw\n",
                dir.path().display()
            ))
            .unwrap();
            let answer = detect(
                &path,
                &names,
                Some(&table),
                Instant::now() + DETECT_BUDGET,
                unexpected_read,
            );
            assert_eq!(answer.mode, "extensionOnly");
            assert_eq!(answer.reason, Some("network"));
            assert!(answer.kinds[0].is_none());
        }
        let missing = MountTable::read(&dir.path().join("missing-mounts"));
        assert_eq!(
            detect(
                &path,
                &names,
                missing.as_ref(),
                Instant::now() + DETECT_BUDGET,
                unexpected_read
            )
            .reason,
            Some("unknown")
        );
        for (raw, reason) in [
            ("sftp:id!/data", "remote"),
            ("smb:id!/data", "remote"),
            ("archive:/tmp/a.zip!/", "archive"),
        ] {
            let remote = crate::validate::parse_path(raw, Path::new("/")).unwrap();
            let answer = detect(
                &remote,
                &names,
                None,
                Instant::now() + DETECT_BUDGET,
                unexpected_read,
            );
            assert_eq!(answer.reason, Some(reason));
            assert!(answer.kinds[0].is_none());
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn detect_file_kinds_reads_local_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("image.dat"), b"\x89PNG\r\n\x1a\n").unwrap();
        fs::write(dir.path().join("text.txt"), b"text").unwrap();
        let path = VPath::local(dir.path()).unwrap();
        let names = ["image.dat".into(), "text.txt".into(), "missing".into()];
        let answer = detect(
            &path,
            &names,
            MountTable::current().as_ref(),
            Instant::now() + DETECT_BUDGET,
            filekind::classify_path_with_table,
        );
        assert_eq!(answer.mode, "content");
        assert_eq!(answer.kinds[0].as_ref().unwrap().kind, "image");
        assert_eq!(answer.kinds[1].as_ref().unwrap().source, "content");
        assert!(answer.kinds[2].is_none());
        assert!(!serde_json::to_string(&answer)
            .unwrap()
            .contains(dir.path().to_str().unwrap()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn detect_file_kinds_respects_budget() {
        let dir = tempfile::tempdir().unwrap();
        let path = VPath::local(dir.path()).unwrap();
        let answer = detect(
            &path,
            &["first.ts".into(), "second.ts".into()],
            MountTable::current().as_ref(),
            Instant::now(),
            unexpected_read,
        );
        assert!(answer.budget_exceeded);
        assert!(answer.kinds.iter().all(Option::is_none));
    }
}
