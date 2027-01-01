#[test]
fn flatpak_opener_reports_exit_and_bounded_stderr() {
    let mut command = Command::new("/bin/sh");
    command.args([
        "-c",
        "printf 'portal refused'; printf 'access denied' >&2; exit 7",
    ]);
    let error = open_flatpak_reporting(command).unwrap_err();
    assert!(error.message.contains("7"));
    assert!(error.message.contains("access denied"));
    let mut command = Command::new("/bin/sh");
    command.args(["-c", "head -c 10000 /dev/zero | tr '\\0' x >&2; exit 3"]);
    let error = open_flatpak_reporting(command).unwrap_err();
    assert!(error.message.len() < 1200);
}
#[test]
fn flatpak_opener_accepts_success() {
    open_flatpak_reporting(Command::new("/bin/true")).unwrap();
}

#[test]
fn close_counts_only_active_states() {
    use dualfile_core::jobs::JobState::*;
    assert_eq!(
        [Queued, Running, Paused, Done, Failed, Cancelled]
            .into_iter()
            .filter(|s| super::active_job(*s))
            .count(),
        3
    );
}
use super::*;
use crate::convert::ResolutionDto;
use std::fs;
use std::sync::mpsc::{channel, Receiver, Sender};

#[test]
fn an_app_started_by_a_quickly_exiting_opener_can_still_write_to_stderr() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("alive");
    // Like xdg-open handing off to a browser: the opener exits at once, the started app
    // writes to the inherited stderr a moment later and must not die of SIGPIPE.
    let mut command = std::process::Command::new("sh");
    command.arg("-c").arg(format!(
        "(sleep 0.3; echo noise >&2; touch '{}') & exit 0",
        marker.display()
    ));
    super::spawn_opener_reporting(command).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    assert!(marker.exists());
}

struct ChannelSink(Mutex<Sender<CoreEventDto>>);
impl EventSink for ChannelSink {
    fn emit(&self, event: CoreEventDto) {
        let _ = lock(&self.0).send(event);
    }
}

#[test]
fn remote_open_copies_into_a_private_0600_file_and_enforces_the_cap() {
    use dualfile_core::error::Result as CoreResult;
    use dualfile_core::vfs::{Caps, Entry, ReplaceMode, WriteFinish, WriteMode};
    use std::io::Read;
    use std::os::unix::fs::PermissionsExt;

    struct Fake {
        size: u64,
        bytes: Vec<u8>,
    }
    impl Vfs for Fake {
        fn list(&self, _p: &VPath) -> CoreResult<Vec<Entry>> {
            unimplemented!()
        }
        fn stat(&self, _p: &VPath) -> CoreResult<Entry> {
            Ok(Entry {
                uid: None,
                gid: None,
                name: "x".into(),
                kind: EntryKind::File,
                size: self.size,
                modified: None,
                mode: None,
                hidden: false,
                link_target: None,
                broken_link: false,
                target_kind: None,
                error: None,
            })
        }
        fn open_read(&self, _p: &VPath) -> CoreResult<Box<dyn Read + Send>> {
            Ok(Box::new(std::io::Cursor::new(self.bytes.clone())))
        }
        fn create_write(&self, _p: &VPath, _m: WriteMode) -> CoreResult<Box<dyn WriteFinish>> {
            unimplemented!()
        }
        fn mkdir(&self, _p: &VPath) -> CoreResult<()> {
            unimplemented!()
        }
        fn rename(&self, _a: &VPath, _b: &VPath, _m: ReplaceMode) -> CoreResult<()> {
            unimplemented!()
        }
        fn read_link(&self, _p: &VPath) -> CoreResult<String> {
            unimplemented!()
        }
        fn create_symlink(&self, _t: &str, _a: &VPath) -> CoreResult<()> {
            unimplemented!()
        }
        fn trash(&self, _p: &VPath) -> CoreResult<()> {
            unimplemented!()
        }
        fn remove_permanent(&self, _p: &VPath) -> CoreResult<()> {
            unimplemented!()
        }
        fn capabilities(&self) -> Caps {
            Caps::default()
        }
    }

    let vpath = parse_path("/srv/bild.png", Path::new("/home/demo")).unwrap();

    // Normal copy: content and name preserved, file is private (0600).
    let fake = Fake {
        size: 5,
        bytes: b"hello".to_vec(),
    };
    let (dir, bytes) = fetch_remote_to_temp(&fake, &vpath, 1024).unwrap();
    assert_eq!(bytes, 5);
    let local = dir.path().join("bild.png");
    assert_eq!(fs::read(&local).unwrap(), b"hello");
    assert_eq!(
        fs::metadata(&local).unwrap().permissions().mode() & 0o777,
        0o600
    );

    // Rejected when the reported size exceeds the cap (nothing is streamed).
    let big = Fake {
        size: 2000,
        bytes: vec![0u8; 10],
    };
    assert!(fetch_remote_to_temp(&big, &vpath, 1024).is_err());

    // Rejected when a lying stat under-reports and the stream exceeds the cap.
    let lying = Fake {
        size: 1,
        bytes: vec![0u8; 4096],
    };
    assert!(fetch_remote_to_temp(&lying, &vpath, 1024).is_err());
}

#[test]
fn remote_open_name_keeps_only_the_last_component() {
    let name = |p: &str| remote_open_name(&parse_path(p, Path::new("/home/demo")).unwrap());
    // Only the final path component is ever used as the local name, so the copy always
    // stays inside its private temp directory (and `parse_path` already rejects `..`).
    assert_eq!(name("/srv/a/b/bild.png"), "bild.png");
    assert_eq!(name("/srv/archiv.tar.gz"), "archiv.tar.gz");
    // A path with no usable final name falls back to a neutral one.
    assert_eq!(name("/"), "datei");
    // A `.desktop` name is neutralised (case-insensitive) so xdg-open shows the copy as
    // text instead of launching it; a name that only contains ".desktop" is untouched.
    assert_eq!(name("/srv/evil.desktop"), "evil.desktop.txt");
    assert_eq!(name("/srv/Evil.DESKTOP"), "Evil.DESKTOP.txt");
    assert_eq!(name("/srv/notes.desktop.txt"), "notes.desktop.txt");
}

#[test]
fn undo_commands_record_and_emit_and_return_fixed_errors() {
    let f = fixture();
    let src = f.file("source/a", "abc");
    let dst = f.dir("dest");
    let job = f
        .state
        .move_items(std::slice::from_ref(&src), &dst)
        .unwrap();
    assert_eq!(f.finish(job).state, JobState::Done);
    let entry = f.state.undo_list().remove(0);
    assert_eq!(entry.kind, "move");
    assert_eq!(entry.label, "undoLabel.move");
    assert!(entry.time > 0);
    f.file("source/a", "occupied");
    let conflict = f.state.undo_run(entry.id);
    assert_eq!(conflict.errors, vec!["conflict"]);
    let status = f
        .state
        .jobs()
        .into_iter()
        .find(|j| j.id == conflict.job_id)
        .unwrap();
    assert_eq!(status.failed[0].path, "");
    assert_eq!(status.failed[0].message, "conflict");
    fs::remove_file(&src).unwrap();
    fs::write(f.p("dest/a"), "different length").unwrap();
    assert_eq!(f.state.undo_run(entry.id).errors, vec!["changed"]);
    let renamed = f.state.rename(&f.p("dest/a"), "b").unwrap();
    assert_eq!(f.state.undo_list()[0].kind, "rename");
    assert!(f.state.undo_run(f.state.undo_list()[0].id).ok);
    assert!(!Path::new(&renamed.new_path).exists());
    assert_eq!(
        f.state.undo_run(f.state.undo_list()[0].id).errors,
        vec!["alreadyUndone"]
    );
    assert_eq!(f.state.undo_run(u64::MAX).errors, vec!["notFound"]);
    let dir = f.state.make_dir(&dst, "new").unwrap();
    assert_eq!(f.state.undo_list()[0].kind, "mkdir");
    fs::write(Path::new(&dir).join("child"), "keep").unwrap();
    assert_eq!(
        f.state.undo_run(f.state.undo_list()[0].id).errors,
        vec!["changed"]
    );
    let events = f.drain();
    assert!(events.contains(&CoreEventDto::UndoChanged));
    assert!(events.contains(&CoreEventDto::DirChanged { path: dst }));
}

#[test]
fn duplicate_makes_copy_in_same_folder_and_undo_removes_it() {
    let f = fixture();
    let src = f.file("d/bild.png", "abc");
    let id = f.state.duplicate(std::slice::from_ref(&src)).unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    assert_eq!(f.read("d/bild_copy.png"), "abc");
    let id = f.state.duplicate(std::slice::from_ref(&src)).unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    assert_eq!(f.read("d/bild_copy2.png"), "abc");
    let entry = f.state.undo_list()[0].clone();
    assert_eq!(entry.kind, "copy");
    assert!(f.state.undo_run(entry.id).ok);
    assert!(!Path::new(&f.p("d/bild_copy2.png")).exists());
    assert!(Path::new(&f.p("d/bild_copy.png")).exists());
    assert!(f.state.duplicate(&[]).is_err());
}

#[test]
fn undo_copy_trash_mkdir_and_move_roundtrip() {
    let f = fixture();
    let src = f.file("source/a", "abc");
    let dst = f.dir("dest");
    let copied = f.state.copy(std::slice::from_ref(&src), &dst).unwrap();
    assert_eq!(f.finish(copied).state, JobState::Done);
    let copy = f.state.undo_list()[0].clone();
    assert_eq!(copy.kind, "copy");
    assert!(f.state.undo_run(copy.id).ok);
    assert!(!Path::new(&f.p("dest/a")).exists());
    // Restore and remove the temporary test payload through the public core path.
    f.state.restore_from_trash(&[f.p("dest/a")]).unwrap();
    let trash = f.state.trash(&[f.p("dest/a")]).unwrap();
    let finished = f.finish(trash);
    assert_eq!(finished.state, JobState::Done);
    assert!(finished
        .report
        .unwrap()
        .warnings
        .iter()
        .any(|(_, code)| code == "undoRecorded"));
    assert!(f.state.jobs.status(trash).unwrap().lane.is_none());
    let entry = f.state.undo_list()[0].clone();
    assert_eq!(entry.kind, "trash");
    assert!(f.state.undo_run(entry.id).ok);
    assert_eq!(f.read("dest/a"), "abc");
    let dir = f.state.make_dir(&dst, "empty").unwrap();
    assert!(f.state.undo_run(f.state.undo_list()[0].id).ok);
    f.state.restore_from_trash(&[dir]).unwrap();
    let target = f.dir("move-target");
    let job = f
        .state
        .move_items(std::slice::from_ref(&src), &target)
        .unwrap();
    f.finish(job);
    assert!(f.state.undo_run(f.state.undo_list()[0].id).ok);
    assert_eq!(fs::read_to_string(src).unwrap(), "abc");
}

#[test]
fn undo_replacement_and_nonlocal_recording_are_excluded() {
    let f = fixture();
    let src = f.file("source/a", "new");
    let dst = f.dir("dest");
    f.file("dest/a", "old");
    let job = f.state.copy(&[src], &dst).unwrap();
    loop {
        if let CoreEventDto::Conflict { .. } = f.events.recv_timeout(WAIT).unwrap() {
            break;
        }
    }
    f.state
        .answer_conflict(
            job,
            ConflictAnswerDto {
                resolution: ResolutionDto::Overwrite,
                apply_to_all: true,
            },
        )
        .unwrap();
    f.finish(job);
    assert!(f.state.undo_list().is_empty());
    let local = VPath::local(f.p("dest/a")).unwrap();
    let remote = VPath::sftp("test", "/a").unwrap();
    let archive = parse_path("archive:/test.zip!/a", Path::new("/")).unwrap();
    let plugin = VPath::plugin("test", "/a").unwrap();
    let recorder = f.state.undo_recorder(vec![]);
    for source in [remote, archive, plugin] {
        recorder.record(f.state.undo.record_move(&[(source, local.clone())], false));
    }
    assert!(f.state.undo_list().is_empty());
    assert!(!f.drain().contains(&CoreEventDto::UndoChanged));
}

#[test]
fn undo_partial_success_retries_only_remaining_items() {
    let f = fixture();
    let a = f.file("src/a", "a");
    let b = f.file("src/b", "b");
    let dest = f.dir("dest");
    let job = f.state.move_items(&[a.clone(), b.clone()], &dest).unwrap();
    f.finish(job);
    let id = f.state.undo_list()[0].id;
    fs::write(&b, "occupied").unwrap();
    let result = f.state.undo_run(id);
    assert_eq!(result.done, 1);
    assert_eq!(result.remaining, 1);
    assert_eq!(result.errors, vec!["conflict"]);
    assert!(!f.state.undo_list()[0].undone);
    assert!(Path::new(&a).exists());
    fs::remove_file(&b).unwrap();
    let result = f.state.undo_run(id);
    assert!(result.ok);
    assert_eq!(result.done, 1);
    assert!(f.state.undo_list()[0].undone);
}

#[test]
fn undo_multirename_simple_batch_and_cycles() {
    let f = fixture();
    f.file("folder/a", "a");
    f.file("folder/b", "b");
    let items = vec![
        RenameItemDto {
            old_name: "a".into(),
            new_name: "c".into(),
        },
        RenameItemDto {
            old_name: "b".into(),
            new_name: "d".into(),
        },
    ];
    let job = f.state.rename_many(&f.p("folder"), &items).unwrap();
    f.finish(job);
    assert_eq!(f.state.undo_list().len(), 1);
    assert_eq!(f.state.undo_run(f.state.undo_list()[0].id).done, 2);
    let items = vec![
        RenameItemDto {
            old_name: "a".into(),
            new_name: "b".into(),
        },
        RenameItemDto {
            old_name: "b".into(),
            new_name: "a".into(),
        },
    ];
    let job = f.state.rename_many(&f.p("folder"), &items).unwrap();
    f.finish(job);
    assert_eq!(f.state.undo_list().len(), 1);
}

struct Fixture {
    state: AppState,
    events: Receiver<CoreEventDto>,
    root: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir_all(root.path().join("home")).unwrap();
    let (tx, events) = channel();
    let state = AppState::new(
        Arc::new(ChannelSink(Mutex::new(tx))),
        root.path().join("home"),
        root.path().join("config"),
    );
    Fixture {
        state,
        events,
        root,
    }
}

impl Fixture {
    fn p(&self, rel: &str) -> String {
        self.root.path().join(rel).to_string_lossy().into_owned()
    }
    fn dir(&self, rel: &str) -> String {
        fs::create_dir_all(self.root.path().join(rel)).unwrap();
        self.p(rel)
    }
    fn file(&self, rel: &str, content: &str) -> String {
        if let Some(parent) = self.root.path().join(rel).parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(self.root.path().join(rel), content).unwrap();
        self.p(rel)
    }
    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.root.path().join(rel)).unwrap_or_default()
    }
    fn finish(&self, id: u64) -> JobStatus {
        self.state.jobs.wait(id).expect("job exists")
    }
    fn drain(&self) -> Vec<CoreEventDto> {
        self.events.try_iter().collect()
    }
}

#[test]
fn only_running_progress_is_throttled() {
    assert!(!bypasses_throttle(JobState::Running));
    for state in [
        JobState::Paused,
        JobState::Queued,
        JobState::Done,
        JobState::Cancelled,
    ] {
        assert!(
            bypasses_throttle(state),
            "{state:?} darf nicht gedrosselt werden"
        );
    }
}

#[test]
fn pause_resume_commands_and_cancel_paused_conflict() {
    let f = fixture();
    assert_eq!(f.state.job_pause(999).unwrap_err().kind, "invalidInput");
    assert_eq!(f.state.job_resume(999).unwrap_err().kind, "invalidInput");
    let src = f.file("source/a", "new");
    let dst = f.dir("dest");
    f.file("dest/a", "old");
    let id = f.state.copy(&[src], &dst).unwrap();
    loop {
        if matches!(
            f.events.recv_timeout(WAIT).unwrap(),
            CoreEventDto::Conflict { .. }
        ) {
            break;
        }
    }
    assert!(f.state.jobs.status(id).unwrap().lane.is_some());
    // Der Worker wartet auf die Konfliktentscheidung und erreicht keinen
    // Prüfpunkt: die Pause wird erst danach wirksam, der Zustand bleibt Running.
    f.state.job_pause(id).unwrap();
    assert_eq!(f.state.jobs.status(id).unwrap().state, JobState::Running);
    f.state.job_resume(id).unwrap();
    f.state.job_pause(id).unwrap();
    f.state.cancel_job(id).unwrap();
    assert_eq!(f.finish(id).state, JobState::Cancelled);
    assert!(f.state.job_resume(id).is_err());
}

const WAIT: Duration = Duration::from_secs(5);

#[test]
fn list_returns_normalized_path_and_entries_and_rejects_bad_input() {
    let f = fixture();
    f.dir("a");
    f.file("a/x.txt", "hello");
    let listing = f.state.list(&format!("{}/", f.p("a"))).unwrap();
    assert_eq!(listing.path, f.p("a"));
    assert_eq!(listing.entries.len(), 1);
    assert_eq!(listing.entries[0].name, "x.txt");
    assert_eq!(listing.entries[0].size, 5);
    assert_eq!(f.state.list("relativ").unwrap_err().kind, "invalidPath");
    assert_eq!(f.state.list("/a/../b").unwrap_err().kind, "invalidPath");
    assert_eq!(f.state.list(&f.p("fehlt")).unwrap_err().kind, "notFound");
}

#[test]
fn tilde_expands_to_the_home_folder() {
    let f = fixture();
    let listing = f.state.list("~").unwrap();
    assert_eq!(listing.path, f.p("home"));
    assert_eq!(f.state.home_dir(), f.p("home"));
}

#[test]
fn copy_runs_as_job_reports_progress_and_refreshes_the_target() {
    let f = fixture();
    let src = f.file("src.txt", "inhalt");
    let dst = f.dir("dst");
    let id = f.state.copy(&[src], &dst).unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Done);
    assert_eq!(f.read("dst/src.txt"), "inhalt");
    let events = f.drain();
    let jobs: Vec<&JobStatusDto> = events
        .iter()
        .filter_map(|e| match e {
            CoreEventDto::Job { status } => Some(status.as_ref()),
            _ => None,
        })
        .collect();
    assert_eq!(jobs.first().map(|s| s.state), Some("queued"));
    assert_eq!(jobs.last().map(|s| s.state), Some("done"));
    assert!(jobs
        .iter()
        .all(|s| s.name == "Kopieren: src.txt" && s.id == id));
    assert!(events.contains(&CoreEventDto::DirChanged { path: dst }));
}

#[test]
fn conflict_blocks_the_job_until_answered_and_never_overwrites_by_default() {
    let f = fixture();
    let src = f.file("a/f.txt", "neu");
    let dst = f.dir("b");
    f.file("b/f.txt", "alt");
    let id = f.state.copy(&[src], &dst).unwrap();
    let conflict = loop {
        match f.events.recv_timeout(WAIT).expect("conflict event") {
            CoreEventDto::Conflict { conflict } => break conflict,
            _ => continue,
        }
    };
    assert_eq!(conflict.job_id, id);
    assert_eq!(conflict.destination_path, f.p("b/f.txt"));
    // While the question is open nothing was touched and the job is still running.
    assert_eq!(f.read("b/f.txt"), "alt");
    assert_eq!(f.state.jobs.status(id).unwrap().state, JobState::Running);
    f.state
        .answer_conflict(
            id,
            ConflictAnswerDto {
                resolution: ResolutionDto::KeepBoth,
                apply_to_all: false,
            },
        )
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    assert_eq!(f.read("b/f.txt"), "alt");
    assert_eq!(f.read("b/f (2).txt"), "neu");
    // The question is closed: a second answer is refused.
    let again = f.state.answer_conflict(
        id,
        ConflictAnswerDto {
            resolution: ResolutionDto::Overwrite,
            apply_to_all: false,
        },
    );
    assert_eq!(again.unwrap_err().kind, "notFound");
}

#[test]
fn cancelling_a_job_that_waits_for_an_answer_ends_it_without_changes() {
    let f = fixture();
    let src = f.file("a/f.txt", "neu");
    let dst = f.dir("b");
    f.file("b/f.txt", "alt");
    let id = f.state.copy(&[src], &dst).unwrap();
    loop {
        if let CoreEventDto::Conflict { .. } = f.events.recv_timeout(WAIT).unwrap() {
            break;
        }
    }
    f.state.cancel_job(id).unwrap();
    assert_eq!(f.finish(id).state, JobState::Cancelled);
    assert_eq!(f.read("b/f.txt"), "alt");
    assert_eq!(f.state.cancel_job(9999).unwrap_err().kind, "notFound");
    // Cancelling a finished job is harmless.
    assert!(f.state.cancel_job(id).is_ok());
}

#[test]
fn copy_validates_sources_and_destination_before_any_job_starts() {
    let f = fixture();
    let file = f.file("f.txt", "x");
    assert_eq!(f.state.copy(&[], &f.p("")).unwrap_err().kind, "invalidPath");
    assert_eq!(
        f.state.copy(&["/".into()], &f.p("")).unwrap_err().kind,
        "invalidPath"
    );
    assert_eq!(
        f.state
            .copy(std::slice::from_ref(&file), &f.p("fehlt"))
            .unwrap_err()
            .kind,
        "notFound"
    );
    assert_eq!(
        f.state
            .copy(std::slice::from_ref(&file), &file)
            .unwrap_err()
            .kind,
        "notDirectory"
    );
    assert_eq!(
        f.state.copy(&["../x".into()], &f.p("")).unwrap_err().kind,
        "invalidPath"
    );
    assert!(f.state.jobs().is_empty());
}

#[test]
fn move_refreshes_source_and_target_folders() {
    let f = fixture();
    let src = f.file("a/m.txt", "m");
    let dst = f.dir("b");
    let id = f.state.move_items(&[src], &dst).unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    assert_eq!(f.read("b/m.txt"), "m");
    assert!(!Path::new(&f.p("a/m.txt")).exists());
    let events = f.drain();
    assert!(events.contains(&CoreEventDto::DirChanged { path: f.p("a") }));
    assert!(events.contains(&CoreEventDto::DirChanged { path: f.p("b") }));
    assert!(f
        .state
        .jobs()
        .iter()
        .any(|j| j.name == "Verschieben: m.txt"));
}

#[test]
fn permanent_delete_needs_the_matching_plan_token_exactly_once() {
    let f = fixture();
    let file = f.file("del/x.txt", "x");
    let other = f.file("del/y.txt", "y");
    let plan = f.state.plan_delete(std::slice::from_ref(&file)).unwrap();
    assert_eq!(plan.files, 1);
    let input = DeletePlanInput {
        token: plan.token.clone(),
    };

    // Wrong confirmation: refused, nothing deleted, plan still usable.
    let wrong = f.state.delete_permanent(&input, "00ff").unwrap_err();
    assert_eq!(wrong.kind, "invalidToken");
    // A token that was never planned is refused even when UI plan and token agree.
    let forged = DeletePlanInput {
        token: "abc".into(),
    };
    assert_eq!(
        f.state.delete_permanent(&forged, "abc").unwrap_err().kind,
        "invalidToken"
    );
    assert!(Path::new(&file).exists());

    let id = f.state.delete_permanent(&input, &plan.token).unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    assert!(!Path::new(&file).exists());
    assert!(Path::new(&other).exists());
    let job = f.state.jobs().into_iter().find(|j| j.id == id).unwrap();
    assert_eq!(job.name, "Löschen: x.txt");
    assert_eq!(job.files_done, 1);

    // Second use of the same plan: refused.
    assert_eq!(
        f.state
            .delete_permanent(&input, &plan.token)
            .unwrap_err()
            .kind,
        "invalidToken"
    );
}

#[test]
fn plan_delete_refuses_the_root_and_relative_paths() {
    let f = fixture();
    assert!(f.state.plan_delete(&["/".into()]).is_err());
    assert!(f.state.plan_delete(&["x".into()]).is_err());
}

#[test]
fn rename_validates_names_and_refuses_to_replace() {
    let f = fixture();
    let a = f.file("a.txt", "a");
    f.file("b.txt", "b");
    for bad in ["", ".", "..", "x/y"] {
        assert_eq!(
            f.state.rename(&a, bad).unwrap_err().kind,
            "invalidName",
            "{bad:?}"
        );
    }
    assert_eq!(f.state.rename(&a, "b.txt").unwrap_err().kind, "exists");
    assert_eq!(f.read("b.txt"), "b");
    let same = f.state.rename(&a, "a.txt").unwrap();
    assert_eq!(same.old_path, same.new_path);
    let done = f.state.rename(&a, "c.txt").unwrap();
    assert_eq!(done.new_path, f.p("c.txt"));
    assert_eq!(f.read("c.txt"), "a");
    assert!(f.drain().contains(&CoreEventDto::DirChanged {
        path: f.root.path().to_string_lossy().into_owned()
    }));
    assert_eq!(f.state.rename("/", "x").unwrap_err().kind, "invalidPath");
}

fn item(old: &str, new: &str) -> RenameItemDto {
    RenameItemDto {
        old_name: old.into(),
        new_name: new.into(),
    }
}

#[test]
fn rename_many_runs_as_a_job_swaps_names_and_announces_the_folder() {
    let f = fixture();
    let folder = f.dir("work");
    f.file("work/a.txt", "A");
    f.file("work/b.txt", "B");
    f.file("work/c.txt", "C");
    let id = f
        .state
        .rename_many(
            &folder,
            &[
                item("a.txt", "b.txt"),
                item("b.txt", "a.txt"),
                item("c.txt", "d.txt"),
            ],
        )
        .unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Done);
    assert!(status.lane.is_none());
    assert_eq!(f.read("work/a.txt"), "B");
    assert_eq!(f.read("work/b.txt"), "A");
    assert_eq!(f.read("work/d.txt"), "C");
    let events = f.drain();
    let states: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            CoreEventDto::Job { status } => Some(status.state),
            _ => None,
        })
        .collect();
    assert_eq!(states.first(), Some(&"queued"));
    assert_eq!(states.last(), Some(&"done"));
    assert!(events.contains(&CoreEventDto::DirChanged { path: folder }));
    assert!(events.iter().any(|e| matches!(
        e,
        CoreEventDto::Job { status } if status.name == "Umbenennen: a.txt (+2)"
    )));
}

#[test]
fn rename_many_collision_fails_the_job_and_changes_nothing() {
    let f = fixture();
    let folder = f.dir("work");
    f.file("work/a.txt", "A");
    f.file("work/keep.txt", "K");
    let id = f
        .state
        .rename_many(&folder, &[item("a.txt", "keep.txt")])
        .unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Failed);
    let report = status.report.expect("report");
    assert_eq!(report.failed.len(), 1);
    assert_eq!(
        report.failed[0].0.path(),
        std::path::Path::new(&f.p("work/a.txt"))
    );
    assert_eq!(f.read("work/a.txt"), "A");
    assert_eq!(f.read("work/keep.txt"), "K");
}

#[test]
fn rename_many_validates_paths_and_names_before_starting_a_job() {
    let f = fixture();
    let folder = f.dir("work");
    f.file("work/a.txt", "A");
    let ok = [item("a.txt", "b.txt")];
    for bad in ["relativ", "/work/../x", "/x\0y", ""] {
        let error = f.state.rename_many(bad, &ok).unwrap_err();
        assert_eq!(error.kind, "invalidPath", "{bad:?}");
    }
    for bad in ["", ".", "..", "x/y", "x\0y", "../a.txt"] {
        assert_eq!(
            f.state
                .rename_many(&folder, &[item("a.txt", bad)])
                .unwrap_err()
                .kind,
            "invalidName",
            "{bad:?}"
        );
        assert_eq!(
            f.state
                .rename_many(&folder, &[item(bad, "x")])
                .unwrap_err()
                .kind,
            "invalidName",
            "{bad:?}"
        );
    }
    assert_eq!(
        f.state.rename_many(&folder, &[]).unwrap_err().kind,
        "invalidInput"
    );
    assert_eq!(f.read("work/a.txt"), "A");
    assert!(f.drain().is_empty(), "no job was started");
}

#[test]
fn rename_many_with_a_missing_folder_fails_the_job_not_the_files() {
    let f = fixture();
    let id = f
        .state
        .rename_many(&f.p("fehlt"), &[item("a", "b")])
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Failed);
}

#[test]
fn synchronous_writes_are_refused_while_mount_helper_holds_the_target() {
    let f = fixture();
    let parent = f.dir("mount");
    let source = f.file("mount/file", "keep");
    let lease = crate::mount_guard::registry()
        .unmount(parent.clone().into())
        .unwrap();
    assert_eq!(f.state.make_dir(&parent, "new").unwrap_err().kind, "busy");
    assert_eq!(f.state.rename(&source, "renamed").unwrap_err().kind, "busy");
    assert_eq!(
        f.state
            .restore_from_trash(std::slice::from_ref(&source))
            .unwrap_err()
            .kind,
        "busy"
    );
    assert_eq!(f.read("mount/file"), "keep");
    drop(lease);
    assert!(f.state.make_dir(&parent, "new").is_ok());
}

#[test]
fn make_dir_creates_validates_and_refuses_duplicates() {
    let f = fixture();
    let parent = f.dir("p");
    let created = f.state.make_dir(&parent, "neu").unwrap();
    assert_eq!(created, f.p("p/neu"));
    assert!(Path::new(&created).is_dir());
    assert_eq!(f.state.make_dir(&parent, "neu").unwrap_err().kind, "exists");
    assert_eq!(
        f.state.make_dir(&parent, "a/b").unwrap_err().kind,
        "invalidName"
    );
    assert_eq!(
        f.state.make_dir("rel", "x").unwrap_err().kind,
        "invalidPath"
    );
}

#[test]
fn make_file_creates_validates_refuses_duplicates_and_undoes_only_while_empty() {
    let f = fixture();
    let parent = f.dir("p");
    let created = f.state.make_file(&parent, "neu.txt").unwrap();
    assert_eq!(created, f.p("p/neu.txt"));
    assert_eq!(f.read("p/neu.txt"), "");
    assert_eq!(f.state.undo_list()[0].kind, "mkfile");
    assert_eq!(
        f.state.make_file(&parent, "neu.txt").unwrap_err().kind,
        "exists"
    );
    assert_eq!(f.read("p/neu.txt"), "");
    assert_eq!(
        f.state.make_file(&parent, "a/b").unwrap_err().kind,
        "invalidName"
    );
    assert_eq!(
        f.state.make_file("rel", "x").unwrap_err().kind,
        "invalidPath"
    );
    fs::write(f.p("p/neu.txt"), "inhalt").unwrap();
    let result = f.state.undo_run(f.state.undo_list()[0].id);
    assert!(!result.ok);
    assert_eq!(f.read("p/neu.txt"), "inhalt");
}

#[test]
fn open_external_only_accepts_existing_paths() {
    let f = fixture();
    assert_eq!(
        f.state.open_external(&f.p("fehlt")).unwrap_err().kind,
        "notFound"
    );
    assert_eq!(
        f.state.open_external("relativ").unwrap_err().kind,
        "invalidPath"
    );
    assert_eq!(
        f.state.open_external("/a\0b").unwrap_err().kind,
        "invalidPath"
    );
}

#[test]
fn xdg_open_cleans_appimage_environment() {
    // Isolate global environment writes from all other tests, including readers.
    const CHILD: &str = "DUALFILE_TEST_APPENV_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "state::tests::xdg_open_cleans_appimage_environment",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    static ENV: Mutex<()> = Mutex::new(());
    let _lock = ENV.lock().unwrap();
    struct Restore(Vec<(&'static str, Option<std::ffi::OsString>)>);
    impl Drop for Restore {
        fn drop(&mut self) {
            for (key, value) in &self.0 {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
    let vars = [
        ("APPDIR", "/tmp/.mount_x"),
        ("HOME", "/"),
        ("APPIMAGE", "/home/me/Dualfile.AppImage"),
        ("PATH", "/tmp/.mount_x/bin:/usr/bin:/bin"),
        ("LD_LIBRARY_PATH", "/tmp/.mount_x/lib"),
        ("XDG_DATA_DIRS", "/tmp/.mount_x/share:/usr/share"),
        ("DUALFILE_TEST_UNKNOWN", "/tmp/.mount_x/unknown"),
    ];
    let _restore = Restore(
        vars.iter()
            .map(|(key, _)| (*key, std::env::var_os(key)))
            .collect(),
    );
    for (key, value) in vars {
        std::env::set_var(key, value);
    }
    let command = xdg_open_command(Path::new("/tmp/file"));
    assert_eq!(command.get_current_dir(), Some(Path::new("/")));
    let changes: std::collections::BTreeMap<_, _> = command.get_envs().collect();
    for key in [
        "APPDIR",
        "APPIMAGE",
        "LD_LIBRARY_PATH",
        "DUALFILE_TEST_UNKNOWN",
    ] {
        assert_eq!(changes.get(std::ffi::OsStr::new(key)), Some(&None), "{key}");
    }
    assert_eq!(
        changes[std::ffi::OsStr::new("PATH")],
        Some(std::ffi::OsStr::new("/usr/bin:/bin"))
    );
    assert_eq!(
        changes[std::ffi::OsStr::new("XDG_DATA_DIRS")],
        Some(std::ffi::OsStr::new("/usr/share"))
    );
    for value in changes.values().flatten() {
        assert!(!value
            .as_encoded_bytes()
            .windows(b"/tmp/.mount_x".len())
            .any(|part| part == b"/tmp/.mount_x"));
    }
}

/// XFCE runs the `Exec=` line of a menu entry handed to `xdg-open`, without asking (#162).
#[test]
fn open_external_never_hands_a_menu_entry_to_xdg_open() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "DUALFILE_TEST_LAUNCHER_LOG";
    let f = fixture();
    let Some(log) = std::env::var_os(CHILD) else {
        // A recording `xdg-open` in a child process, so that nothing is really opened.
        let stub = PathBuf::from(f.p("xdg-open"));
        fs::write(&stub, format!("#!/bin/sh\necho \"$1\" >> \"${CHILD}\"\n")).unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var("PATH").unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "state::tests::open_external_never_hands_a_menu_entry_to_xdg_open",
                "--nocapture",
            ])
            .env(CHILD, f.p("log"))
            .env("XDG_RUNTIME_DIR", f.root.path())
            .env(
                "PATH",
                format!("{}:{path}", stub.parent().unwrap().display()),
            )
            .status()
            .unwrap();
        assert!(status.success());
        return;
    };
    let entry = "[Desktop Entry]\nType=Application\nName=x\nExec=true\n";
    for name in ["Rechnung.pdf.desktop", "X.DeskTop", ".desktop", "plain.txt"] {
        fs::write(f.p(name), entry).unwrap();
    }
    let link = |target: &str, name: &str| std::os::unix::fs::symlink(target, f.p(name)).unwrap();
    link("X.DeskTop", "Link.pdf");
    link("Link.pdf", "Link2.pdf");
    link("plain.txt", "named.desktop");
    for name in [
        "Rechnung.pdf.desktop",
        "X.DeskTop",
        ".desktop",
        "Link.pdf",
        "Link2.pdf",
        "named.desktop",
    ] {
        let result = f.state.open_external(&f.p(name));
        assert_eq!(result.unwrap_err().kind, "launcherNotOpened", "{name}");
    }
    // The viewer still shows it as text.
    let shown = dualfile_core::lister::detect_kind(entry.as_bytes(), "X.DeskTop");
    assert_eq!(shown.kind, dualfile_core::lister::FileKind::Text);
    // Everything else still reaches the opener, and only that.
    f.state.open_external(&f.p("plain.txt")).unwrap();
    let opened = fs::read_to_string(&log).unwrap();
    assert_eq!(opened, format!("{}\n", f.p("plain.txt")));

    // Archive members are opened as private copies. Use the same recording stub.
    f.file("src/a.txt", "alpha");
    pack_zip(&f, "pack.zip", &["src"]);
    let archive = f.p("pack.zip");
    let before = fs::read(&archive).unwrap();
    f.state
        .open_external(&arch(&archive, "/src/a.txt"))
        .unwrap();
    let kept = f.state.open_temp.lock().unwrap();
    let copy = kept.last().unwrap().0.path().join("a.txt");
    assert_eq!(fs::read_to_string(&copy).unwrap(), "alpha");
    assert_eq!(
        fs::read_to_string(log).unwrap(),
        format!("{opened}{}\n", copy.display())
    );
    assert_eq!(fs::read(archive).unwrap(), before);
}

#[test]
fn xdg_open_is_started_directly_with_one_argument() {
    let command = xdg_open_command(Path::new("/tmp/a b; rm -rf x"));
    assert_eq!(command.get_program(), "xdg-open");
    let args: Vec<_> = command.get_args().collect();
    assert_eq!(args, ["/tmp/a b; rm -rf x"]);
}

#[test]
fn settings_load_fresh_save_validate_and_round_trip() {
    let f = fixture();
    let loaded = f.state.load_settings();
    assert_eq!(loaded.outcome, crate::convert::LoadOutcomeDto::Fresh);
    let mut changed = loaded.settings.clone();
    changed.theme = "papier".into();
    changed.show_parent_entry = false;
    for (window, root) in changed
        .session
        .windows
        .iter_mut()
        .zip(["archive:/tmp/a.zip!/", "conn:p1!/"])
    {
        window.tabs[0].path = root.into();
        window.tabs[0].lock_root = Some(root.into());
    }
    f.state.save_settings(&changed).unwrap();
    let again = f.state.load_settings();
    assert_eq!(again.outcome, crate::convert::LoadOutcomeDto::Loaded);
    assert_eq!(again.settings.theme, "papier");
    assert!(!again.settings.show_parent_entry);
    assert_eq!(again.settings.session, changed.session);
    changed.accent = "rot".into();
    assert_eq!(
        f.state.save_settings(&changed).unwrap_err().kind,
        "invalidSettings"
    );
    assert!(f.root.path().join("config/settings.json").exists());
}

#[test]
fn lister_commands_validate_paths_before_touching_anything() {
    let f = fixture();
    for bad in ["relativ/datei", "/a/../b", "/a\0b", ""] {
        assert_eq!(
            f.state.file_info(bad).unwrap_err().kind,
            "invalidPath",
            "{bad:?}"
        );
        assert_eq!(
            f.state.read_block(bad, 0, 10).unwrap_err().kind,
            "invalidPath",
            "{bad:?}"
        );
        let found = f
            .state
            .find_in_file(bad, b"x", 0, DirectionDto::Forward, false);
        assert_eq!(found.unwrap_err().kind, "invalidPath", "{bad:?}");
    }
    assert_eq!(
        f.state.file_info(&f.p("fehlt")).unwrap_err().kind,
        "notFound"
    );
}

#[test]
fn lister_commands_read_info_blocks_and_search_a_file() {
    let f = fixture();
    let path = f.file("home/a.txt", "Hallo Welt, hallo Mond");
    let info = f.state.file_info(&path).unwrap();
    assert_eq!((info.size, info.kind), (22, "text"));
    assert_eq!(f.state.read_block(&path, 6, 4).unwrap(), b"Welt");
    // `~` works like in the other commands.
    assert_eq!(f.state.read_block("~/a.txt", 0, 5).unwrap(), b"Hallo");
    let found = f
        .state
        .find_in_file(&path, b"HALLO", 1, DirectionDto::Forward, true)
        .unwrap();
    assert_eq!(found, SearchResultDto::Found { offset: 12 });
    let none = f
        .state
        .find_in_file(&path, b"Sonne", 0, DirectionDto::Forward, false)
        .unwrap();
    assert_eq!(none, SearchResultDto::NotFound);
    let empty = f
        .state
        .find_in_file(&path, b"", 0, DirectionDto::Forward, false);
    assert_eq!(empty.unwrap_err().kind, "invalidInput");
}

#[test]
fn read_block_never_returns_more_than_one_mebibyte() {
    let f = fixture();
    let path = f.p("big.bin");
    fs::write(&path, vec![7u8; (1 << 20) + 10]).unwrap();
    assert_eq!(
        f.state.read_block(&path, 0, u64::MAX).unwrap().len(),
        1 << 20
    );
    assert_eq!(
        f.state.read_block(&path, 0, 1 << 30).unwrap().len(),
        1 << 20
    );
}

#[test]
fn lister_commands_refuse_folders_and_special_files() {
    let f = fixture();
    let dir = f.dir("ordner");
    assert_eq!(f.state.file_info(&dir).unwrap_err().kind, "isADirectory");
    assert!(f.state.read_block(&dir, 0, 1).is_err());
    let fifo = f.p("pipe");
    std::process::Command::new("mkfifo")
        .arg(&fifo)
        .status()
        .unwrap();
    let (sender, receiver) = std::sync::mpsc::channel();
    let state = Arc::new(f.state);
    std::thread::spawn(move || {
        let _ = sender.send(state.read_block(&fifo, 0, 1).map(|_| ()));
    });
    let result = receiver
        .recv_timeout(Duration::from_secs(10))
        .expect("a FIFO must not block the command");
    assert_eq!(result.unwrap_err().kind, "unsupported");
}

#[test]
fn cancel_search_flags_the_registered_search_and_a_finished_search_unregisters() {
    let f = fixture();
    f.state.cancel_search(); // nothing running
    let path = f.p("long.bin");
    fs::write(&path, vec![0u8; 8 << 20]).unwrap();
    let state = Arc::new(f.state);
    // Register a pending flag like a running search would, then cancel it.
    let flag = Arc::new(AtomicBool::new(false));
    *lock(&state.search) = Some(Arc::clone(&flag));
    state.cancel_search();
    assert!(flag.load(Ordering::Relaxed));
    // A new search replaces the registered one and cancels it.
    let result = state
        .find_in_file(&path, b"x", 0, DirectionDto::Forward, false)
        .unwrap();
    assert_eq!(result, SearchResultDto::NotFound);
    assert!(
        lock(&state.search).is_none(),
        "finished search unregisters itself"
    );
}

#[test]
fn watch_reports_changes_in_the_watched_folder_and_validates_input() {
    let f = fixture();
    let dir = f.dir("w");
    assert_eq!(
        f.state.watch(&["rel".into()]).unwrap_err().kind,
        "invalidPath"
    );
    let many: Vec<String> = (0..=MAX_WATCHED).map(|i| format!("/x{i}")).collect();
    assert!(f.state.watch(&many).is_err());
    f.state.watch(std::slice::from_ref(&dir)).unwrap();
    f.drain();
    f.file("w/new.txt", "x");
    let event = f.events.recv_timeout(WAIT).expect("dirChanged");
    assert_eq!(event, CoreEventDto::DirChanged { path: dir });
    f.state.watch(&[]).unwrap();
}

#[test]
fn shutdown_cancels_a_job_waiting_for_an_answer() {
    let f = fixture();
    let src = f.file("a/f.txt", "neu");
    let dst = f.dir("b");
    f.file("b/f.txt", "alt");
    let id = f.state.copy(&[src], &dst).unwrap();
    loop {
        if let CoreEventDto::Conflict { .. } = f.events.recv_timeout(WAIT).unwrap() {
            break;
        }
    }
    f.state.shutdown();
    assert_eq!(f.state.jobs.status(id).unwrap().state, JobState::Cancelled);
    assert_eq!(f.read("b/f.txt"), "alt");
}

#[test]
fn cancellation_unblocks_an_item_error_and_preserves_other_jobs() {
    let f = fixture();
    let source = f.file("a/missing.txt", "gone");
    fs::remove_file(&source).unwrap();
    let dst = f.dir("b");
    let id = f.state.copy(&[source], &dst).unwrap();
    loop {
        if let CoreEventDto::ItemError { error } = f.events.recv_timeout(WAIT).unwrap() {
            assert_eq!(error.job_id, id);
            assert_eq!(error.name, "missing.txt");
            assert!(!error
                .message
                .contains(f.root.path().to_string_lossy().as_ref()));
            break;
        }
    }
    assert_eq!(f.state.active_jobs_count(), 1);
    f.state.cancel_job(id).unwrap();
    f.state.jobs.wait(id).unwrap();
    assert_eq!(f.state.jobs.status(id).unwrap().state, JobState::Cancelled);
    assert_eq!(f.state.active_jobs_count(), 0);
    let source = f.file("a/ok.txt", "ok");
    let other = f.state.copy(&[source], &dst).unwrap();
    f.state.jobs.wait(other).unwrap();
    assert_eq!(f.state.jobs.status(other).unwrap().state, JobState::Done);
}

#[test]
fn progress_is_throttled_per_job() {
    let mut throttle = Throttle::default();
    let start = Instant::now();
    let step = Duration::from_millis(40);
    assert!(throttle.allow(1, start, PROGRESS_INTERVAL));
    assert!(!throttle.allow(1, start + step, PROGRESS_INTERVAL));
    assert!(throttle.allow(2, start + step, PROGRESS_INTERVAL));
    assert!(throttle.allow(1, start + PROGRESS_INTERVAL, PROGRESS_INTERVAL));
    throttle.forget(1);
    assert!(throttle.allow(1, start + PROGRESS_INTERVAL, PROGRESS_INTERVAL));
}

#[test]
fn job_names_count_the_additional_items() {
    let p = |s: &str| VPath::local(s).unwrap();
    assert_eq!(describe("Kopieren", &[p("/a/x")]), "Kopieren: x");
    assert_eq!(
        describe("Kopieren", &[p("/a/x"), p("/a/y"), p("/b/z")]),
        "Kopieren: x (+2)"
    );
}

#[test]
fn job_titles_are_language_neutral() {
    let p = |s: &str| VPath::local(s).unwrap();
    assert_eq!(
        title_of("copy", &[p("/a/x")]),
        JobTitleDto::new("copy", "x", 0)
    );
    assert_eq!(
        title_of("move", &[p("/a/x"), p("/a/y"), p("/b/z")]),
        JobTitleDto::new("move", "x", 2)
    );
}

// ------------------------------------------------------------ Archives (phase 4b)

fn failures(status: &JobStatus) -> Vec<String> {
    status.report.as_deref().map_or_else(Vec::new, |report| {
        report
            .failed
            .iter()
            .map(|(path, error)| format!("{}: {error}", path.path().display()))
            .collect()
    })
}

/// Packs `files` (relative to the fixture root) into `<root>/<name>` and waits.
fn pack_zip(f: &Fixture, name: &str, files: &[&str]) {
    let sources: Vec<String> = files.iter().map(|rel| f.p(rel)).collect();
    let id = f
        .state
        .pack_archive(&sources, &f.p(""), name, PackFormatDto::Zip)
        .unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Done, "{:?}", failures(&status));
}

/// IPC text of `inner` in the archive file at `file` (with `%` and `!` encoded).
fn arch(file: &str, inner: &str) -> String {
    format!(
        "archive:{}!{inner}",
        file.replace('%', "%25").replace('!', "%21")
    )
}

fn assert_read_only<T: std::fmt::Debug>(result: Result<T, UiError>) {
    let error = result.unwrap_err();
    assert_eq!(error.kind, "readOnly", "{error:?}");
    assert_eq!(error.message, "Archive sind schreibgeschützt");
}

#[test]
fn pack_archive_roundtrip_then_list_view_and_extract_through_archive_paths() {
    let f = fixture();
    f.file("src/a.txt", "alpha");
    f.file("src/sub/b.txt", "beta");
    pack_zip(&f, "pack.zip", &["src"]);
    let zip = f.p("pack.zip");
    // the folder of the new file was announced
    assert!(f.drain().contains(&CoreEventDto::DirChanged {
        path: f.root.path().to_string_lossy().into_owned()
    }));
    // listing: the archive root and a folder inside; the path comes back in IPC format
    let root = f.state.list(&arch(&zip, "/")).unwrap();
    assert_eq!(root.path, arch(&zip, "/"));
    assert_eq!(root.entries.len(), 1);
    assert_eq!(root.entries[0].name, "src");
    let inner = f.state.list(&arch(&zip, "/src/")).unwrap();
    assert_eq!(inner.path, arch(&zip, "/src"));
    let mut names: Vec<_> = inner.entries.iter().map(|e| e.name.clone()).collect();
    names.sort();
    assert_eq!(names, ["a.txt", "sub"]);
    // viewer paths: file info and block reading work inside the archive
    let file = arch(&zip, "/src/a.txt");
    assert_eq!(f.state.file_info(&file).unwrap().size, 5);
    assert_eq!(f.state.read_block(&file, 1, 3).unwrap(), b"lph");
    // search inside the archive file
    let found = f
        .state
        .find_in_file(&file, b"ph", 0, DirectionDto::Forward, false)
        .unwrap();
    assert!(
        matches!(found, SearchResultDto::Found { offset: 2 }),
        "{found:?}"
    );
    // extracting = the normal copy with a source in the archive
    let out = f.dir("out");
    let id = f.state.copy(&[arch(&zip, "/src/sub"), file], &out).unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Done, "{:?}", failures(&status));
    assert_eq!(f.read("out/sub/b.txt"), "beta");
    assert_eq!(f.read("out/a.txt"), "alpha");
    assert_eq!(f.state.undo_list()[0].kind, "copy");
    assert!(f
        .state
        .jobs()
        .iter()
        .any(|job| job.name == "Entpacken: sub (+1)"));
    // broken or missing archive paths answer with clear errors
    assert_eq!(
        f.state.list(&arch(&zip, "/nope")).unwrap_err().kind,
        "notFound"
    );
    f.file("plain.zip", "just text");
    let error = f.state.list(&arch(&f.p("plain.zip"), "/")).unwrap_err();
    assert_eq!(error.kind, "archive");
    assert_eq!(
        f.state.list("archive:/x.zip!/../../etc").unwrap_err().kind,
        "invalidPath"
    );
}

#[test]
fn archive_names_with_exclamation_and_percent_marks_work() {
    let f = fixture();
    f.file("x.txt", "x");
    let id = f
        .state
        .pack_archive(
            &[f.p("x.txt")],
            &f.p(""),
            "we!rd%name.zip",
            PackFormatDto::TarGz,
        )
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    let zip = f.p("we!rd%name.zip");
    let text = arch(&zip, "/");
    assert!(text.contains("we%21rd%25name.zip"), "{text}");
    let listing = f.state.list(&text).unwrap();
    assert_eq!(listing.path, text);
    assert_eq!(listing.entries[0].name, "x.txt");
}

#[test]
fn every_writing_command_refuses_archive_paths_and_leaves_the_archive_alone() {
    let f = fixture();
    f.file("src/a.txt", "alpha");
    pack_zip(&f, "pack.zip", &["src"]);
    let zip = f.p("pack.zip");
    let before = fs::read(&zip).unwrap();
    let jobs_before = f.state.jobs().len();
    let inside = arch(&zip, "/src/a.txt");
    let folder = arch(&zip, "/src");
    let local = f.file("local.txt", "local");
    let out = f.dir("out");
    assert_read_only(f.state.copy(std::slice::from_ref(&local), &folder));
    assert_read_only(f.state.move_items(std::slice::from_ref(&local), &folder));
    assert_read_only(f.state.move_items(std::slice::from_ref(&inside), &out));
    assert_read_only(f.state.trash(std::slice::from_ref(&inside)));
    assert_read_only(f.state.plan_delete(std::slice::from_ref(&inside)));
    assert_read_only(f.state.restore_from_trash(std::slice::from_ref(&inside)));
    assert_read_only(f.state.rename(&inside, "b.txt"));
    assert_read_only(f.state.make_dir(&folder, "neu"));
    assert_read_only(f.state.make_file(&folder, "neu.txt"));
    assert_read_only(f.state.rename_many(
        &folder,
        &[RenameItemDto {
            old_name: "a.txt".into(),
            new_name: "b.txt".into(),
        }],
    ));
    assert_read_only(
        f.state
            .pack_archive(&[local], &folder, "x.zip", PackFormatDto::Zip),
    );
    assert_eq!(fs::read(&zip).unwrap(), before);
    assert_eq!(f.state.jobs().len(), jobs_before, "nothing was queued");
    assert_eq!(f.read("src/a.txt"), "alpha");
    assert_eq!(fs::read_dir(f.p("out")).unwrap().count(), 0);
}

#[test]
fn the_core_refuses_too_when_a_job_reaches_it_with_an_archive_destination() {
    // belt and braces: ops::copy itself checks `is_read_only`
    let f = fixture();
    f.file("src/a.txt", "alpha");
    pack_zip(&f, "pack.zip", &["src"]);
    let zip = dualfile_core::parse_ipc_path(&arch(&f.p("pack.zip"), "/src")).unwrap();
    let local = VPath::local(f.p("src/a.txt")).unwrap();
    let vfs = f.state.router.vfs_for(&zip).unwrap();
    let report = ops::copy(&LocalVfs, &[local], &*vfs, &zip, None, &JobHandle::silent());
    assert_eq!(report.failed.len(), 1);
}

#[test]
fn pack_archive_never_replaces_checks_input_and_cancels_cleanly() {
    let f = fixture();
    f.file("src/a.txt", "alpha");
    f.file("other/a.txt", "other");
    f.file("precious.zip", "precious");
    let source = f.p("src");
    let call = |name: &str| {
        f.state.pack_archive(
            std::slice::from_ref(&source),
            &f.p(""),
            name,
            PackFormatDto::SevenZ,
        )
    };
    assert_eq!(call("precious.zip").unwrap_err().kind, "exists");
    assert_eq!(f.read("precious.zip"), "precious");
    assert_eq!(call("a/b.7z").unwrap_err().kind, "invalidName");
    assert_eq!(call("..").unwrap_err().kind, "invalidName");
    assert_eq!(
        f.state
            .pack_archive(
                std::slice::from_ref(&source),
                &f.p("missing"),
                "x.7z",
                PackFormatDto::Zip
            )
            .unwrap_err()
            .kind,
        "notFound"
    );
    assert_eq!(
        f.state
            .pack_archive(
                std::slice::from_ref(&source),
                &f.p("src/a.txt"),
                "x.7z",
                PackFormatDto::Zip
            )
            .unwrap_err()
            .kind,
        "notDirectory"
    );
    assert_eq!(
        f.state
            .pack_archive(&[], &f.p(""), "x.7z", PackFormatDto::Zip)
            .unwrap_err()
            .kind,
        "invalidPath"
    );
    // sources from two different places are refused (one job reads through one place)
    pack_zip(&f, "two.zip", &["other"]);
    let mixed = f.state.pack_archive(
        &[f.p("src"), arch(&f.p("two.zip"), "/other")],
        &f.p(""),
        "m.zip",
        PackFormatDto::Zip,
    );
    assert_eq!(mixed.unwrap_err().kind, "invalidInput");
    // the archive inside the source folder is refused by the core: reported, not created
    let id = f
        .state
        .pack_archive(&[f.p("src")], &f.p("src"), "in.zip", PackFormatDto::Zip)
        .unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Failed);
    assert!(!f.root.path().join("src/in.zip").exists());
    // every format of the UI produces a readable archive
    for (format, name) in [
        (PackFormatDto::Zip, "f.zip"),
        (PackFormatDto::TarGz, "f.tar.gz"),
        (PackFormatDto::TarBz2, "f.tar.bz2"),
        (PackFormatDto::TarXz, "f.tar.xz"),
        (PackFormatDto::SevenZ, "f.7z"),
    ] {
        let id = f
            .state
            .pack_archive(std::slice::from_ref(&source), &f.p(""), name, format)
            .unwrap();
        assert_eq!(f.finish(id).state, JobState::Done, "{name}");
        let listing = f.state.list(&arch(&f.p(name), "/src")).unwrap();
        assert_eq!(listing.entries[0].name, "a.txt", "{name}");
    }
}

#[test]
fn a_cancelled_pack_job_leaves_no_archive_and_no_staging_file() {
    let f = fixture();
    // enough data for many blocks so that the cancel arrives while the job is running
    let big = "x".repeat(8 << 20);
    for i in 0..4 {
        f.file(&format!("src/f{i}.bin"), &big);
    }
    let id = f
        .state
        .pack_archive(&[f.p("src")], &f.p(""), "c.tar.xz", PackFormatDto::TarXz)
        .unwrap();
    f.state.cancel_job(id).unwrap();
    let status = f.finish(id);
    assert!(
        matches!(status.state, JobState::Cancelled | JobState::Done),
        "{:?}",
        status.state
    );
    if status.state == JobState::Cancelled {
        let names: Vec<_> = fs::read_dir(f.p(""))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(!names.iter().any(|n| n.contains("c.tar.xz")), "{names:?}");
    }
}

#[test]
fn watching_an_archive_location_watches_the_folder_of_its_archive_file() {
    let nested = dualfile_core::parse_ipc_path("archive:archive:/a/b/o.zip%21/in.tar!/x").unwrap();
    assert_eq!(watch_target(&nested), PathBuf::from("/a/b"));
    assert_eq!(
        watch_target(&VPath::local("/a/b").unwrap()),
        PathBuf::from("/a/b")
    );
    let f = fixture();
    f.file("x.txt", "x");
    pack_zip(&f, "w.zip", &["x.txt"]);
    f.state.watch(&[arch(&f.p("w.zip"), "/")]).unwrap();
}

mod thumbnail_commands {
    use super::*;
    use dualfile_core::thumbs::ThumbStatus;

    fn status(f: &Fixture, batch: u64, raw: &str, allow: bool) -> ThumbStatus {
        f.state.thumbnail_get(batch, raw, allow).status
    }

    #[test]
    fn local_pictures_are_served_and_the_cache_lies_beside_an_explicit_config_dir() {
        let f = fixture();
        crate::thumbnails::tests::image_bytes(&f.root.path().join("a.png"));
        assert_eq!(status(&f, 1, &f.p("a.png"), false), ThumbStatus::Ok);
        let info = f.state.thumbnail_cache_info();
        assert_eq!(info.files, 1);
        assert!(f.root.path().join("config/cache/thumbnails").is_dir());
        f.state.thumbnail_cache_clear();
        assert_eq!(f.state.thumbnail_cache_info().files, 0);
    }

    #[test]
    fn bad_locations_answer_without_error_and_without_network() {
        let f = fixture();
        f.file("note.txt", "x");
        assert_eq!(
            status(&f, 1, &f.p("note.txt"), false),
            ThumbStatus::Unsupported
        );
        assert_eq!(
            status(&f, 1, &f.p("missing.png"), false),
            ThumbStatus::Unreadable
        );
        for raw in ["", "relative/a.png", "../a.png", "/a/../b.png", "/a\0b.png"] {
            assert_eq!(
                status(&f, 1, raw, false),
                ThumbStatus::Unreadable,
                "{raw:?}"
            );
        }
        // Remote locations: off without permission, whether or not the connection exists.
        for raw in [
            "sftp:c1!/a.png",
            "webdav:c1!/a.png",
            "smb:c1!/a.png",
            "conn:p1!/a.png",
        ] {
            let expected = if raw.starts_with("conn:") {
                // A profile path that does not resolve (not connected) is unreadable.
                ThumbStatus::Unreadable
            } else {
                ThumbStatus::RemoteOff
            };
            assert_eq!(status(&f, 1, raw, false), expected, "{raw}");
        }
        // With permission a location without an open connection fails without a connect.
        assert_eq!(
            status(&f, 1, "sftp:c1!/a.png", true),
            ThumbStatus::Unreadable
        );
    }

    #[test]
    fn the_size_limit_comes_from_the_settings_and_applies_per_batch() {
        let f = fixture();
        let big = f.root.path().join("big.jpg");
        fs::File::create(&big).unwrap().set_len(65 << 20).unwrap();
        // Default 256 MB: read (and found unreadable, it is no image).
        assert_eq!(
            status(&f, 1, &f.p("big.jpg"), false),
            ThumbStatus::Unreadable
        );
        let s = settings::Settings {
            thumb_max_file_mb: 64,
            ..settings::Settings::default()
        };
        settings::save(&f.state.config_dir, &s, false).unwrap();
        // The batch that already started keeps its limits; a new batch uses the new ones.
        assert_eq!(
            status(&f, 1, &f.p("big.jpg"), false),
            ThumbStatus::Unreadable
        );
        assert_eq!(status(&f, 2, &f.p("big.jpg"), false), ThumbStatus::TooLarge);
    }

    #[test]
    fn thumbnail_mount_override_controls_access_before_loading() {
        let mut f = fixture();
        let picture = f.root.path().join("a.png");
        crate::thumbnails::tests::image_bytes(&picture);
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1);
        fs::File::open(&picture)
            .unwrap()
            .set_times(fs::FileTimes::new().set_accessed(old))
            .unwrap();

        const LOCAL_ROOT: &str = "1 0 0:1 / / rw - ext4 fake rw\n";
        for (index, table) in ["", LOCAL_ROOT.trim_end()].into_iter().enumerate() {
            f.state.mount_override = Some(Arc::from(table));
            assert_eq!(
                status(&f, index as u64, &f.p("a.png"), false),
                ThumbStatus::Unavailable
            );
        }
        let network = format!(
            "{LOCAL_ROOT}2 1 0:2 / {} rw - nfs fake rw\n",
            f.root.path().display()
        );
        f.state.mount_override = Some(Arc::from(network));
        assert_eq!(status(&f, 3, &f.p("a.png"), false), ThumbStatus::RemoteOff);
        assert_eq!(fs::metadata(&picture).unwrap().accessed().unwrap(), old);
        assert_eq!(f.state.thumbnail_cache_info().files, 0);

        f.state.mount_override = Some(Arc::from(LOCAL_ROOT));
        assert_eq!(status(&f, 4, &f.p("a.png"), false), ThumbStatus::Ok);
    }

    #[test]
    fn cancelling_a_batch_stops_its_files() {
        let f = fixture();
        crate::thumbnails::tests::image_bytes(&f.root.path().join("a.png"));
        f.state.thumbnail_cancel_batch(9);
        assert_eq!(status(&f, 9, &f.p("a.png"), false), ThumbStatus::Cancelled);
        assert_eq!(status(&f, 10, &f.p("a.png"), false), ThumbStatus::Ok);
    }
}

fn mount_for(f: &mut Fixture, path: &str, fs: &str) {
    f.state.mount_override = Some(Arc::from(format!("1 0 0:1 / {path} rw - {fs} fake rw")));
}

#[test]
fn check_names_profiles_order_and_input_bounds() {
    let mut f = fixture();
    let dest = f.dir("fat");
    mount_for(&mut f, &dest, "vfat");
    let names = ["ok", "a:b", "A", "a", "a\\b"].map(str::to_owned);
    let result = f.state.check_names(&dest, &names).unwrap();
    assert_eq!(result.profile, "compatible");
    assert_eq!(
        result.issues,
        [
            None,
            Some("forbiddenChar"),
            Some("duplicate"),
            Some("duplicate"),
            Some("backslash")
        ]
    );
    let result = f.state.check_names(&f.p("ext"), &names).unwrap();
    assert_eq!(result.profile, "standard");
    assert_eq!(result.issues, [None, None, None, None, Some("backslash")]);
    assert_eq!(
        f.state.check_names("relative", &names).unwrap_err().kind,
        "invalidPath"
    );
    assert_eq!(
        f.state
            .check_names(&dest, &vec![String::new(); MAX_ITEMS + 1])
            .unwrap_err()
            .kind,
        "invalidInput"
    );
}

#[test]
fn writes_and_pack_validate_the_destination_profile() {
    let mut f = fixture();
    let fat = f.dir("fat");
    let standard = f.dir("standard");
    mount_for(&mut f, &fat, "fuseblk");
    let first = f.file("fat/first", "a");
    let second = f.file("fat/second", "b");
    let plain = f.file("standard/first", "a");
    for err in [
        f.state.rename(&first, "a:b").unwrap_err(),
        f.state.make_dir(&fat, "a:b").unwrap_err(),
        f.state.make_file(&fat, "a:b").unwrap_err(),
        f.state
            .rename_many(&fat, &[item("first", "a:b")])
            .unwrap_err(),
        f.state
            .pack_archive(
                std::slice::from_ref(&plain),
                &fat,
                "a:b.zip",
                PackFormatDto::Zip,
            )
            .unwrap_err(),
    ] {
        assert_eq!(err.kind, "invalidName");
    }
    let id = f
        .state
        .rename_many(&fat, &[item("first", "A"), item("second", "a")])
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Failed);
    assert_eq!(f.read("fat/first"), "a");
    assert_eq!(f.read("fat/second"), "b");
    assert!(Path::new(&second).exists());

    f.state.make_dir(&standard, "a:b").unwrap();
    f.state.make_file(&standard, "c:d").unwrap();
    f.state.rename(&plain, "e:f").unwrap();
    let id = f
        .state
        .rename_many(&standard, &[item("e:f", "g:h")])
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    let source = f.p("standard/g:h");
    let id = f
        .state
        .pack_archive(&[source], &standard, "a:b.zip", PackFormatDto::Zip)
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
}

#[test]
fn compatible_preflight_rejects_all_writes_and_does_not_expose_archive_paths() {
    let mut f = fixture();
    let dst = f.dir("dst");
    let root = f.dir("src");
    f.file("src/deep/bad:name", "a");
    f.file("src/deep/NUL.txt", "b");
    pack_zip(&f, "private.zip", &["src"]);
    mount_for(&mut f, &dst, "cifs");
    let archive_source = arch(&f.p("private.zip"), "/src");
    let ids = [
        f.state.copy(std::slice::from_ref(&root), &dst).unwrap(),
        f.state
            .move_items(std::slice::from_ref(&root), &dst)
            .unwrap(),
        f.state
            .copy_with_folder(&[archive_source], &dst, Some("extract"))
            .unwrap(),
    ];
    for id in ids {
        let status = f.finish(id);
        assert_eq!(status.state, JobState::Failed);
        let dto = job_status_dto(id, "", &status);
        assert_eq!(dto.files_done, 0);
        assert_eq!(dto.name_problem_count, 2);
        let mut names = dto
            .failed
            .iter()
            .map(|error| error.path.as_str())
            .collect::<Vec<_>>();
        names.sort_unstable();
        assert_eq!(names, ["NUL.txt", "bad:name"]);
        assert!(!serde_json::to_string(&dto.failed)
            .unwrap()
            .contains("private.zip"));
    }
    assert_eq!(fs::read_dir(&dst).unwrap().count(), 0);
    assert_eq!(f.read("src/deep/bad:name"), "a");
    let plain = f.dir("plain");
    let id = f.state.copy(&[root], &plain).unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    assert_eq!(f.read("plain/src/deep/bad:name"), "a");
}

#[test]
fn compatible_duplicate_checks_descendants_and_generated_root() {
    let mut f = fixture();
    let fat = f.dir("fat");
    let src = f.dir("fat/tree");
    f.file("fat/tree/A", "a");
    f.file("fat/tree/a", "b");
    let reserved = f.dir("fat/CON.txt");
    mount_for(&mut f, &fat, "vfat");
    let id = f.state.duplicate(std::slice::from_ref(&src)).unwrap();
    let dto = job_status_dto(id, "", &f.finish(id));
    assert_eq!(dto.state, "failed");
    assert_eq!(dto.name_problem_count, 2);
    assert!(!Path::new(&f.p("fat/tree_copy")).exists());
    // A folder suffix leaves the reserved stem before the first dot intact.
    let id = f.state.duplicate(&[reserved]).unwrap();
    assert_eq!(f.finish(id).state, JobState::Failed);
    assert!(!Path::new(&f.p("fat/CON.txt_copy")).exists());
}

#[test]
fn undo_copy_keeps_foreign_content_and_undo_extract_journals_its_folder() {
    let f = fixture();
    let src = f.dir("tree");
    f.file("tree/ours", "copy");
    let out = f.dir("out");
    let id = f.state.copy(&[src], &out).unwrap();
    assert_eq!(f.finish(id).state, JobState::Done);
    f.file("out/tree/foreign", "keep");
    let result = f.state.undo_run(f.state.undo_list()[0].id);
    assert!(result.ok);
    assert_eq!(result.done, 1);
    assert_eq!(result.items[0].name, "ours");
    assert!(!Path::new(&f.p("out/tree/ours")).exists());
    assert_eq!(f.read("out/tree/foreign"), "keep");
    pack_zip(&f, "sample.zip", &["tree"]);
    let archive = arch(&f.p("sample.zip"), "/tree/ours");
    let existing = f.dir("out/existing");
    for folder in ["extract", "existing"] {
        let id = f
            .state
            .copy_with_folder(std::slice::from_ref(&archive), &out, Some(folder))
            .unwrap();
        let status = f.finish(id);
        assert_eq!(status.state, JobState::Done);
        assert_eq!(
            status.report.unwrap().created_dirs.len(),
            usize::from(folder == "extract")
        );
        let entry = &f.state.undo_list()[0];
        assert_eq!(entry.kind, "copy");
        let result = f.state.undo_run(entry.id);
        assert!(result.ok);
        assert_eq!(result.done, 1);
        assert_eq!(result.removed_dirs, usize::from(folder == "extract"));
        assert_eq!(
            Path::new(&f.p(&format!("out/{folder}"))).exists(),
            folder == "existing"
        );
        assert!(!Path::new(&f.p(&format!("out/{folder}/ours"))).exists());
    }
    assert!(Path::new(&existing).is_dir());
}

#[test]
fn undo_merged_move_recreates_the_source_tree() {
    let f = fixture();
    let from = f.dir("from/tree");
    f.file("from/tree/new-child/ours", "copy");
    f.dir("from/tree/empty");
    let to = f.dir("to/tree");
    f.file("to/tree/foreign", "keep");
    let id = f.state.move_items(&[from], &f.p("to")).unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Done);
    assert!(!Path::new(&f.p("from/tree")).exists());
    assert!(Path::new(&to).is_dir());
    let result = f.state.undo_run(f.state.undo_list()[0].id);
    assert!(result.ok, "{result:?}");
    assert_eq!(result.done, 1);
    assert_eq!(f.read("from/tree/new-child/ours"), "copy");
    assert!(Path::new(&f.p("from/tree/empty")).is_dir());
    assert!(!Path::new(&f.p("to/tree/new-child/ours")).exists());
    assert_eq!(f.read("to/tree/foreign"), "keep");
}

#[test]
fn undo_uses_size_on_locally_mounted_network_paths() {
    let mut f = fixture();
    let dir = f.dir("net");
    let before = f.file("net/before", "size");
    mount_for(&mut f, &dir, "nfs");
    f.state.rename(&before, "after").unwrap();
    let after = f.p("net/after");
    fs::File::open(&after)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let id = f.state.undo_list()[0].id;
    let mount = f.state.mount_override.take();
    mount_for(&mut f, &dir, "ext4");
    assert_eq!(f.state.undo_run(id).errors, ["changed"]);
    f.state.mount_override = mount;
    fs::write(&after, "wrong size").unwrap();
    assert_eq!(f.state.undo_run(id).errors, ["changed"]);
    fs::write(&after, "size").unwrap();
    fs::File::open(&after)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    let result = f.state.undo_run(f.state.undo_list()[0].id);
    assert!(result.ok);
    assert_eq!(f.read("net/before"), "size");
}

#[test]
fn compatible_extract_limit_or_cancellation_precedes_destination_mkdir() {
    let mut f = fixture();
    f.file("src/tree/one", "one");
    f.file("src/tree/two", "two");
    pack_zip(&f, "sample.zip", &["src/tree"]);
    let dest = f.dir("fat");
    mount_for(&mut f, &dest, "vfat");
    f.state.name_scan_limits = (1, 200);
    let source = arch(&f.p("sample.zip"), "/tree");
    let id = f
        .state
        .copy_with_folder(&[source], &dest, Some("extract"))
        .unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Failed);
    assert!(status.report.unwrap().name_check_incomplete);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    assert!(f.state.undo_list().is_empty());

    f.state.name_scan_limits = ops::NAME_SCAN_LIMITS;
    f.state.transfer_checkpoint = Some(|phase, job| {
        if phase == TransferCheckpoint::AfterNameScan {
            job.cancel();
        }
    });
    let source = arch(&f.p("sample.zip"), "/tree");
    let id = f
        .state
        .copy_with_folder(&[source], &dest, Some("extract"))
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Cancelled);
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 0);
    assert!(f.state.undo_list().is_empty());
}

#[test]
fn cancelled_after_extract_mkdir_records_and_removes_the_empty_folder() {
    let mut f = fixture();
    f.file("src/one", "one");
    pack_zip(&f, "sample.zip", &["src/one"]);
    let dest = f.dir("out");
    f.state.transfer_checkpoint = Some(|phase, job| {
        if phase == TransferCheckpoint::AfterMkdir {
            job.cancel();
        }
    });
    let id = f
        .state
        .copy_with_folder(&[arch(&f.p("sample.zip"), "/one")], &dest, Some("extract"))
        .unwrap();
    assert_eq!(f.finish(id).state, JobState::Cancelled);
    assert_eq!(fs::read_dir(f.p("out/extract")).unwrap().count(), 0);
    assert!(f.drain().contains(&CoreEventDto::UndoChanged));
    let entry = &f.state.undo_list()[0];
    assert_eq!(entry.kind, "copy");
    let result = f.state.undo_run(entry.id);
    assert!(result.ok);
    assert_eq!((result.done, result.removed_dirs), (0, 1));
    assert!(!Path::new(&f.p("out/extract")).exists());
    assert!(f.drain().contains(&CoreEventDto::UndoChanged));
}

#[test]
fn compatible_rename_many_checks_unselected_names_that_stay() {
    let mut f = fixture();
    let dir = f.dir("fat");
    f.file("fat/source", "source");
    f.file("fat/Keep.txt", "keep");
    mount_for(&mut f, &dir, "vfat");
    let id = f
        .state
        .rename_many(&dir, &[item("source", "keep.txt")])
        .unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Failed);
    assert_eq!(
        job_status_dto(id, "", &status).failed[0].kind.as_deref(),
        Some("invalidName")
    );
    assert_eq!(f.read("fat/source"), "source");
    assert_eq!(f.read("fat/Keep.txt"), "keep");
    assert!(!Path::new(&f.p("fat/keep.txt")).exists());
}

#[test]
fn compatible_move_within_one_mount_keeps_the_rename_path() {
    use std::os::unix::fs::MetadataExt;
    let mut f = fixture();
    let mount = f.dir("fat");
    let dest = f.dir("fat/to");
    let source = f.file("fat/from/tree/child", "payload");
    let inode = fs::metadata(&source).unwrap().ino();
    mount_for(&mut f, &mount, "vfat");
    let id = f.state.move_items(&[f.p("fat/from/tree")], &dest).unwrap();
    let status = f.finish(id);
    assert_eq!(status.state, JobState::Done);
    assert!(status.report.unwrap().created_dirs.is_empty());
    assert_eq!(fs::metadata(f.p("fat/to/tree/child")).unwrap().ino(), inode);
    assert!(!Path::new(&source).exists());
}

#[test]
fn exclusion_status_resolves_active_profiles_without_contacting_backend() {
    use dualfile_core::exclude::{
        ExclusionRule, ExclusionScope, ExclusionSettings, RuleKind, Target,
    };
    use dualfile_remote::{manager::ConnectionInfo, trust::Protocol};

    let f = fixture();
    let mut settings = f.state.load_settings().settings;
    let base = f.p("volume");
    let rule = |id: &str, scope, pattern: &str| ExclusionRule {
        id: id.into(),
        enabled: true,
        scope,
        note: String::new(),
        kind: RuleKind::Glob {
            pattern: pattern.into(),
            target: Target::Both,
            ignore_case: false,
        },
    };
    settings.exclusions = ExclusionSettings {
        rules: vec![
            rule("volume", ExclusionScope::Place(base.clone()), "*.tmp"),
            rule(
                "server",
                ExclusionScope::Place("conn:p1!/data".into()),
                "*.tmp",
            ),
            rule("invalid", ExclusionScope::Everywhere, "[bad"),
        ],
        ..Default::default()
    }
    .into();
    f.state.save_settings(&settings).unwrap();
    let preview = |roots: &[&str]| {
        let roots: Vec<_> = roots.iter().map(|root| (*root).to_owned()).collect();
        serde_json::to_value(f.state.exclusion_status(&roots).unwrap()).unwrap()
    };
    assert_eq!(
        preview(&[]),
        serde_json::json!({"rulesActive":21,"rulesInvalid":1})
    );
    assert_eq!(preview(&[&base])["rulesActive"], 22);
    assert_eq!(preview(&["archive:/test.zip!/data"])["rulesActive"], 21);
    assert_eq!(preview(&["conn:p1!/data"])["rulesActive"], 21);
    let active = crate::connections::ActiveConnection {
        info: ConnectionInfo {
            id: "runtime".into(),
            name: "test".into(),
            host: "invalid".into(),
            port: 22,
            user: "test".into(),
            protocol: Protocol::Sftp,
            tls: None,
            root: VPath::sftp("runtime", "/").unwrap(),
        },
    };
    lock(&f.state.connections.active).insert("p1".into(), active);
    assert_eq!(
        preview(&["conn:p1!/data"]),
        serde_json::json!({"rulesActive":22,"rulesInvalid":1})
    );
    assert_eq!(preview(&["sftp:runtime!/data/sub"])["rulesActive"], 22);
    assert_eq!(preview(&["sftp:runtime!/data2"])["rulesActive"], 21);
}

#[test]
fn rename_many_review_checks_sources_after_a_delayed_job_start() {
    let f = fixture();
    f.file("review/a", "a");
    let source = f.file("review/b", "b");
    f.file("review/c", "c");
    let folder = f.p("review");
    let expected = ["a", "b", "c"].map(|name| {
        let metadata = fs::metadata(f.p(&format!("review/{name}"))).unwrap();
        crate::convert::RenameExpectedDto {
            kind: "file".into(),
            size: metadata.len(),
            modified: metadata.modified().ok().map(crate::convert::millis),
        }
    });
    let gates = (0..2)
        .map(|_| {
            let (release, wait) = channel();
            let id = f
                .state
                .submit_job("hold".into(), vec![], move |_| {
                    Box::new(move |_| {
                        let _ = wait.recv_timeout(std::time::Duration::from_secs(10));
                        OpReport::default()
                    })
                })
                .unwrap();
            (id, release)
        })
        .collect::<Vec<_>>();
    let id = f
        .state
        .rename_many_reviewed(
            &folder,
            &[item("a", "b"), item("b", "d"), item("c", "e")],
            &expected,
        )
        .unwrap();
    fs::write(&source, "changed after confirmation").unwrap();
    for (_, release) in gates {
        release.send(()).unwrap();
    }
    let status = f.finish(id);
    let dto = f.state.jobs().into_iter().find(|job| job.id == id).unwrap();
    assert_eq!(dto.done_paths, [f.p("review/e")]);
    let report = status.report.unwrap();
    assert_eq!(report.done, [VPath::local(f.p("review/e")).unwrap()]);
    assert_eq!(report.skipped.len(), 2);
    assert_eq!(fs::read_to_string(f.p("review/a")).unwrap(), "a");
    assert_eq!(
        fs::read_to_string(source).unwrap(),
        "changed after confirmation"
    );
    assert!(!std::path::Path::new(&f.p("review/d")).exists());
}

#[test]
fn interrupted_job_reports_changes_in_event_and_snapshot_but_undo_stays_private() {
    for undo in [false, true] {
        let f = fixture();
        let source = f.file("from/file", "copy");
        let src = VPath::local(&source).unwrap();
        let dest = VPath::local(f.dir("to")).unwrap();
        let id = f
            .state
            .submit_job(
                if undo { "Rückgängig" } else { "Copy" }.into(),
                vec![],
                move |_| {
                    Box::new(move |job| {
                        ops::copy(&LocalVfs, &[src], &LocalVfs, &dest, None, job);
                        panic!("private payload");
                    })
                },
            )
            .unwrap();
        assert_eq!(f.finish(id).state, JobState::Failed);
        let dto = f.state.jobs().into_iter().find(|job| job.id == id).unwrap();
        assert_eq!(dto.files_done, 1);
        assert!(f
            .drain()
            .into_iter()
            .any(|e| matches!(e, CoreEventDto::Job { status } if *status == dto)));
        assert!(!serde_json::to_string(&dto)
            .unwrap()
            .contains("private payload"));
        if undo {
            assert!(dto.done_paths.is_empty());
            assert_eq!(dto.panic_changes, Some(vec![]));
        } else {
            assert_eq!(dto.done_paths, [source]);
            assert_eq!(dto.panic_changes, Some(vec![f.p("to/file")]));
        }
    }
}

#[test]
fn copy_job_does_not_expose_review_done_paths() {
    let f = fixture();
    let source = f.file("from/file", "copy");
    let destination = f.dir("to");
    let id = f.state.copy(&[source], &destination).unwrap();
    let status = f.finish(id);
    assert_eq!(status.report.unwrap().done.len(), 1);
    let dto = f.state.jobs().into_iter().find(|job| job.id == id).unwrap();
    assert_eq!(dto.files_done, 1);
    assert!(serde_json::to_value(dto)
        .unwrap()
        .get("donePaths")
        .is_none());
}

fn saved_sort_rule() -> dualfile_core::sort::SortRule {
    use dualfile_core::sort::{DateSource, SortRule, SortWhen};
    SortRule {
        id: "pictures".into(),
        name: "Pictures".into(),
        enabled: true,
        when: SortWhen {
            extensions: vec!["jpg".into()],
            ..Default::default()
        },
        date: DateSource::Modified,
        target: "sorted".into(),
    }
}

#[test]
#[cfg(target_os = "linux")]
fn sort_plan_token_is_single_use_and_run_does_not_replan() {
    let f = fixture();
    f.file("source/a.jpg", "a");
    f.file("source/b.jpg", "b");
    let source = f.p("source");
    let target = f.dir("target");
    let mut settings = f.state.load_settings().settings;
    settings.sort.rules.push(saved_sort_rule());
    f.state.save_settings(&settings).unwrap();
    let plan = serde_json::to_value(f.state.sort_plan(&source, &target, None).unwrap()).unwrap();
    let token = plan["token"].as_str().unwrap();
    f.file("source/new.jpg", "new");
    fs::remove_file(f.p("source/b.jpg")).unwrap();
    assert_eq!(
        f.state
            .sort_run("missing", vec!["a.jpg".into()])
            .unwrap_err()
            .kind,
        "invalidToken"
    );
    assert_eq!(
        f.state
            .sort_run(token, vec!["new.jpg".into()])
            .unwrap_err()
            .kind,
        "invalidInput"
    );
    assert!(f.state.sort_plan_page(token, 0, 1000).is_ok());
    let id = f
        .state
        .sort_run(token, vec!["a.jpg".into(), "b.jpg".into()])
        .unwrap();
    f.finish(id);
    assert_eq!(
        f.state
            .sort_run(token, vec!["a.jpg".into()])
            .unwrap_err()
            .kind,
        "invalidToken"
    );
    assert_eq!(f.read("target/sorted/a.jpg"), "a");
    assert_eq!(f.read("source/new.jpg"), "new");
    assert!(!std::path::Path::new(&f.p("target/sorted/new.jpg")).exists());
    let status = f.state.jobs().into_iter().find(|job| job.id == id).unwrap();
    assert_eq!(status.done_paths, [f.p("source/a.jpg")]);
    assert!(status
        .warnings
        .iter()
        .any(|message| message.message == "sourceMissing"));
    assert!(status
        .warnings
        .iter()
        .any(|message| message.message == "undoRecorded"));
    assert!(f.drain().iter().any(
        |event| matches!(event, CoreEventDto::DirChanged { path } if path == &f.p("target/sorted"))
    ));
    let history = f.state.undo_list();
    assert_eq!(history.len(), 1);
    let restored = f.state.undo_run(history[0].id);
    assert!(restored.errors.is_empty());
    assert_eq!(f.read("source/a.jpg"), "a");
    assert!(!std::path::Path::new(&f.p("target/sorted")).exists());
}

#[test]
fn sort_commands_refuse_archive_remote_and_trash() {
    let f = fixture();
    let local = f.dir("local");
    let paths = [
        format!("archive:{}!/", f.p("archive.zip")),
        "sftp:missing!/".into(),
        "trash:/".into(),
        "/".into(),
    ];
    for invalid in paths {
        for (source, target) in [(&invalid, &local), (&local, &invalid)] {
            let error = f.state.sort_plan(source, target, None).err().unwrap();
            assert!(
                matches!(error.kind.as_str(), "unsupported" | "invalidInput"),
                "{error:?}"
            );
        }
    }
}

#[test]
fn sort_plan_reads_rules_from_saved_settings() {
    let f = fixture();
    f.file("source/a.jpg", "a");
    let target = f.dir("target");
    let mut settings = f.state.load_settings().settings;
    let empty =
        serde_json::to_value(f.state.sort_plan(&f.p("source"), &target, None).unwrap()).unwrap();
    assert_eq!(empty["counts"]["unassigned"], 1);
    settings.sort.rules.push(saved_sort_rule());
    f.state.save_settings(&settings).unwrap();
    let assigned =
        serde_json::to_value(f.state.sort_plan(&f.p("source"), &target, None).unwrap()).unwrap();
    assert_eq!(assigned["rows"][0]["targetDir"], "sorted");
    settings.sort.rules[0].when = Default::default();
    assert!(f.state.save_settings(&settings).is_err());
    let retained = f.state.load_settings().settings;
    assert_eq!(retained.sort.rules, [saved_sort_rule()]);
    f.file("source/.git", "");
    let problem = f
        .state
        .sort_plan(&f.p("source"), &target, None)
        .err()
        .unwrap();
    assert_eq!(problem.kind, "projectFolder");
    assert_eq!(problem.label.as_deref(), Some("exclude.builtin.git.label"));
}

#[test]
fn job_status_reports_all_rows_for_sort() {
    let f = fixture();
    let report = ops::OpReport {
        done: (0..20_000)
            .map(|id| VPath::local(f.p(&format!("done/{id}"))).unwrap())
            .collect(),
        skipped: (0..20_000)
            .map(|id| VPath::local(f.p(&format!("skipped/{id}"))).unwrap())
            .collect(),
        warnings: (0..20_000)
            .map(|id| {
                (
                    VPath::local(f.p(&format!("skipped/{id}"))).unwrap(),
                    "sourceChanged".into(),
                )
            })
            .collect(),
        ..Default::default()
    };
    lock(&f.state.shared.metas).insert(
        1,
        JobMeta {
            name: "Sort".into(),
            title: Some(JobTitleDto::new("sort", "source", 0)),
            dirs: vec![],
            undo: false,
        },
    );
    let dto = f.state.shared.status_dto(
        1,
        &JobStatus {
            state: JobState::Done,
            files_done: 0,
            name_scan_entries: 0,
            bytes_done: 0,
            bytes_total: 0,
            bytes_per_second: 0.0,
            report: Some(Arc::new(report)),
            eta_seconds: None,
            queue_position: None,
            lane: None,
        },
    );
    assert_eq!(
        (dto.done_paths.len(), dto.skipped.len(), dto.warnings.len()),
        (20_000, 20_000, 20_000)
    );
}

#[test]
fn transfer_review_is_single_use_and_reports_only_selected_rows() {
    let f = fixture();
    let sources = [f.file("in/a", "a"), f.file("in/b", "b")];
    let dto = f
        .state
        .plan_transfer(&sources, &f.dir("out"), false, None)
        .unwrap();
    let token = dto["token"].as_str().unwrap();
    let edited = f.state.edit_transfer(token, 0, "new".into()).unwrap();
    assert!(f.state.run_transfer(token, &[0], &[]).is_err());
    let token = edited["token"].as_str().unwrap();
    let id = f.state.run_transfer(token, &[0], &[]).unwrap();
    let status = f.finish(id);
    assert_eq!(
        f.state.shared.status_dto(id, &status).done_paths,
        vec![sources[0].clone()]
    );
    assert!(f.state.run_transfer(token, &[0], &[]).is_err());
    assert_eq!(f.read("out/new"), "a");
    assert!(!Path::new(&f.p("out/b")).exists());
}

#[test]
fn external_tools_start_from_the_accepted_list_not_from_the_file() {
    use dualfile_core::external_tool::{ExternalTool, PaneContext, ToolContext};
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("config");
    let record = dir.path().join("record");
    fs::write(
        &record,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$1.tmp\"; mv \"$1.tmp\" \"$1\"\n",
    )
    .unwrap();
    fs::set_permissions(&record, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(dir.path().join("a %fr.txt"), "").unwrap();
    let tool = |out: &str| ExternalTool {
        id: "t1".into(),
        name: "Record".into(),
        program: "~/record".into(),
        args: vec![dir.path().join(out).to_string_lossy().into(), "%fl".into()],
        shortcut: String::new(),
    };
    let (tx, _rx) = channel();
    let state = AppState::new(
        Arc::new(ChannelSink(Mutex::new(tx))),
        dir.path().into(),
        config.clone(),
    );
    let home = dir.path().to_string_lossy().into_owned();
    let mut context = ToolContext {
        left: PaneContext {
            files: vec![format!("{home}/a %fr.txt")],
            dir: home.clone(),
            dirs: vec![],
        },
        ..ToolContext::default()
    };
    assert_eq!(
        state.external_tool_run("t1", &context).unwrap_err().kind,
        "toolUnknown"
    );

    let mut settings = SettingsDto::from(&settings::Settings::default());
    settings.external_tools = vec![tool("accepted")];
    state.save_settings(&settings).unwrap();
    // Changed behind the UI: must not be what starts.
    let mut foreign = settings::load(&config).0;
    foreign.external_tools = vec![tool("foreign")];
    settings::save(&config, &foreign, false).unwrap();
    // Opening the terminal reads the file, too.
    assert_eq!(state.terminal_shell(), foreign.terminal_shell);

    state.external_tool_run("t1", &context).unwrap();
    let out = dir.path().join("accepted");
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !out.exists() {
        assert!(std::time::Instant::now() < end, "tool did not run");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        fs::read_to_string(&out).unwrap(),
        format!("{}\n{home}/a %fr.txt\n", out.display())
    );
    assert!(!dir.path().join("foreign").exists());

    context.left.dir = "sftp:1!/srv".into();
    let error = state.external_tool_run("t1", &context).unwrap_err();
    assert_eq!(
        (error.kind.as_str(), error.label.as_deref()),
        ("toolNotLocal", Some("l"))
    );
    // Loading accepts the file again, exactly like the UI does.
    assert_eq!(
        state.load_settings().settings.external_tools,
        vec![tool("foreign")]
    );
}

#[test]
fn transfer_keeps_the_verify_mode_of_its_preview() {
    use std::os::unix::fs::MetadataExt;
    let f = fixture();
    let source = f.file("in/a", "a");
    let inode = std::fs::metadata(&source).unwrap().ino();
    let mut settings = f.state.load_settings().settings;
    settings.verify_policy = dualfile_core::ops::VerifyPolicy::Never;
    f.state.save_settings(&settings).unwrap();
    let dto = f
        .state
        .plan_transfer(&[source], &f.dir("out"), true, None)
        .unwrap();
    assert_eq!(dto["rows"][0]["needsSpace"], false);
    settings.verify_policy = dualfile_core::ops::VerifyPolicy::Always;
    f.state.save_settings(&settings).unwrap();
    let id = f
        .state
        .run_transfer(dto["token"].as_str().unwrap(), &[0], &[])
        .unwrap();
    f.finish(id);
    assert_eq!(std::fs::metadata(f.p("out/a")).unwrap().ino(), inode);
}

/// A private folder on another file system than the fixture, for moves that cannot rename.
#[cfg(target_os = "linux")]
fn other_drive(f: &Fixture) -> tempfile::TempDir {
    use std::os::unix::fs::MetadataExt;
    let dev = fs::metadata(f.root.path()).unwrap().dev();
    ["/dev/shm", "/var/tmp", env!("CARGO_MANIFEST_DIR")]
        .into_iter()
        .filter(|path| fs::metadata(path).is_ok_and(|meta| meta.dev() != dev))
        .find_map(|path| {
            tempfile::Builder::new()
                .prefix("dualfile-test-")
                .tempdir_in(path)
                .ok()
        })
        .expect("ein zweites beschreibbares Dateisystem (etwa /dev/shm)")
}

#[test]
#[cfg(target_os = "linux")]
fn a_move_to_another_drive_is_undone_as_a_job() {
    let f = fixture();
    let other = other_drive(&f);
    let file = f.file("src/a.txt", "alpha");
    f.file("src/tree/sub/b.txt", "beta");
    let tree = f.p("src/tree");
    let dest = other.path().to_string_lossy().into_owned();
    let job = f.state.move_items(&[file.clone(), tree], &dest).unwrap();
    assert!(f.finish(job).report.unwrap().failed.is_empty());
    assert!(!Path::new(&file).exists() && other.path().join("tree/sub/b.txt").exists());
    let entry = f.state.undo_list().remove(0);
    let result = f.state.undo_run(entry.id);
    assert_eq!(result.errors, Vec::<&str>::new());
    assert!(result.ok);
    assert_eq!((result.done, result.remaining), (2, 0));
    assert_eq!(f.read("src/a.txt"), "alpha");
    assert_eq!(f.read("src/tree/sub/b.txt"), "beta");
    assert!(fs::read_dir(other.path()).unwrap().next().is_none());
    assert!(f.state.undo_list()[0].undone);
    // It ran as a job of its own, which the job bar can show and cancel.
    assert!(result.job_id > job);
}

#[test]
#[cfg(target_os = "linux")]
fn a_partly_failed_move_and_its_undo_name_the_copies_in_both_places() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let other = other_drive(&f);
    f.file("src/tree/a.txt", "alpha");
    let stuck = f.file("src/tree/locked/x.txt", "chi");
    let locked = f.root.path().join("src/tree/locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o500)).unwrap();
    let dest = other.path().to_string_lossy().into_owned();
    let job = f.state.move_items(&[f.p("src/tree")], &dest).unwrap();
    // The user is asked about the file that cannot be deleted and skips it.
    loop {
        if let CoreEventDto::ItemError { error } = f.events.recv_timeout(WAIT).unwrap() {
            let skip = crate::item_error::ErrorDecisionDto::Skip;
            f.state.answer_item_error(error.job_id, skip).unwrap();
            break;
        }
    }
    let report = f.finish(job).report.unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(report.failed.len(), 1);
    assert!(report
        .warnings
        .iter()
        .any(|(_, code)| code == "partlyMoved"));
    let copy = other.path().join("tree/locked/x.txt");
    assert!(Path::new(&stuck).exists() && copy.exists());

    let entry = f.state.undo_list().remove(0);
    let result = f.state.undo_run(entry.id);
    assert_eq!(result.errors, Vec::<&str>::new());
    assert_eq!((result.done, result.kept_copies), (1, 1));
    assert_eq!(f.read("src/tree/a.txt"), "alpha");
    // Undo deletes nothing it did not move: the copy stays, and so does the original.
    assert_eq!(fs::read(&copy).unwrap(), b"chi");
    assert_eq!(f.read("src/tree/locked/x.txt"), "chi");
}

/// Runs the calling test once more in a user and mount namespace of its own, where it may
/// mount. Says whether this already is that run; where such namespaces are off, it is skipped.
#[cfg(target_os = "linux")]
fn in_namespace(test: &str) -> bool {
    use std::process::Command;
    if std::env::var_os("DUALFILE_TEST_NAMESPACE").is_some() {
        return true;
    }
    let unshare = || {
        let mut command = Command::new("unshare");
        command.arg("-Urm");
        command
    };
    if !unshare().arg("true").status().is_ok_and(|s| s.success()) {
        eprintln!("übersprungen: keine eigenen Namensräume ({test})");
        return false;
    }
    let status = unshare()
        .arg(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture"])
        .env("DUALFILE_TEST_NAMESPACE", "1")
        .status()
        .unwrap();
    assert!(status.success(), "{test} im eigenen Namensraum");
    false
}

#[test]
#[cfg(target_os = "linux")]
fn a_folder_with_a_drive_mounted_inside_says_what_lies_where_and_can_be_undone() {
    if !in_namespace(
        "state::tests::a_folder_with_a_drive_mounted_inside_says_what_lies_where_and_can_be_undone",
    ) {
        return;
    }
    for way in ["plain", "checked", "plan"] {
        let f = fixture();
        let other = other_drive(&f);
        f.file("src/tree/a.txt", "alpha");
        let stick = f.root.path().join("src/tree/stick");
        fs::create_dir(&stick).unwrap();
        let mount = std::process::Command::new("mount")
            .args(["-t", "tmpfs", "none"])
            .arg(&stick)
            .status();
        assert!(mount.unwrap().success());
        fs::write(stick.join("x.txt"), "chi").unwrap();
        let dest = other.path().to_string_lossy().into_owned();
        let job = if way == "plan" {
            let plan = f.state.plan_transfer(&[f.p("src/tree")], &dest, true, None);
            let token = plan.unwrap()["token"].as_str().unwrap().to_owned();
            f.state.run_transfer(&token, &[0], &[]).unwrap()
        } else {
            let mut settings = f.state.load_settings().settings;
            settings.verify_policy = match way {
                "checked" => dualfile_core::ops::VerifyPolicy::Always,
                _ => dualfile_core::ops::VerifyPolicy::Never,
            };
            f.state.save_settings(&settings).unwrap();
            f.state.move_items(&[f.p("src/tree")], &dest).unwrap()
        };
        let report = loop {
            if let Ok(CoreEventDto::ItemError { error }) =
                f.events.recv_timeout(Duration::from_millis(50))
            {
                let skip = crate::item_error::ErrorDecisionDto::Skip;
                f.state.answer_item_error(error.job_id, skip).unwrap();
            }
            if let Some(report) = f.state.jobs.status(job).and_then(|status| status.report) {
                break report;
            }
        };
        let kept = fs::read(stick.join("x.txt"));
        let undo = f
            .state
            .undo_list()
            .first()
            .map(|entry| f.state.undo_run(entry.id));
        let after = fs::read(stick.join("x.txt"));
        let unmount = std::process::Command::new("umount").arg(&stick).status();
        assert!(unmount.unwrap().success());
        // The drive is left alone, by the move and by its undo.
        assert_eq!(
            (kept.unwrap(), after.unwrap()),
            (b"chi".to_vec(), b"chi".to_vec())
        );
        assert!(!other.path().join("tree/stick/x.txt").exists());
        let reasons: Vec<_> = report
            .failed
            .iter()
            .map(|(_, error)| error.to_string())
            .collect();
        assert_eq!(report.failed.len(), 1, "{way}: {reasons:?}");
        assert!(reasons[0].contains("eingehängt"), "{way}: {reasons:?}");
        // Whatever was copied without leaving its place is named ...
        let copied = other.path().join("tree/a.txt").exists();
        let stayed = Path::new(&f.p("src/tree/a.txt")).exists();
        let warned = report
            .warnings
            .iter()
            .any(|(_, code)| code == "partlyMoved");
        assert_eq!(copied && stayed, warned, "{way}: {:?}", report.warnings);
        // ... and undo is honest about it: nothing is deleted at either place.
        let undo = undo.unwrap_or_else(|| panic!("{way}: kein Eintrag zum Rückgängigmachen"));
        assert_eq!(undo.errors, Vec::<&str>::new());
        assert_eq!(f.read("src/tree/a.txt"), "alpha");
        if copied && stayed {
            assert_eq!((undo.done, undo.kept_copies), (0, 1));
            assert!(other.path().join("tree/a.txt").exists());
        }
    }
}

#[test]
fn only_the_checked_local_program_is_started() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let body = "#!/bin/sh\necho started > out\n";
    // Written by a child process, otherwise a parallel test may cause ETXTBSY.
    let script = |rel: &str| {
        let path = f.p(rel);
        let status = std::process::Command::new("/bin/sh")
            .args(["-c", "printf %s \"$2\" > \"$1\" && chmod 755 \"$1\"", "sh"])
            .args([&path, body])
            .status()
            .unwrap();
        assert!(status.success());
        path
    };
    f.dir("in");
    let tool = script("in/tool");
    let program = f.state.program_check(&tool).unwrap().unwrap();
    let kind = |path: &str, token: &str| f.state.program_run(path, token, false).unwrap_err().kind;
    assert_eq!(kind(&tool, "1:2:3"), "runChanged");
    assert!(!Path::new(&f.p("in/out")).exists());
    f.state.program_run(&tool, &program.token, false).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while f.read("in/out") != "started\n" {
        assert!(std::time::Instant::now() < end, "did not run");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }

    let text = f.file("in/a.txt", "a");
    fs::set_permissions(&text, fs::Permissions::from_mode(0o777)).unwrap();
    assert_eq!(f.state.program_check(&text).unwrap(), None);
    // A name the listing could not read may mean another file.
    let unclear = script("in/x\u{fffd}");
    assert_eq!(f.state.program_check(&unclear).unwrap(), None);
    assert_eq!(kind(&unclear, &program.token), "runChanged");
    // Only local files: never what lies in an archive or on a server.
    let inside = format!("archive:{}!/tool", f.p("in/x.zip"));
    assert_eq!(f.state.program_check(&inside).unwrap(), None);
    assert_eq!(kind(&inside, &program.token), "runChanged");
    assert!(!matches!(
        f.state.program_check("sftp:1!/bin/sh"),
        Ok(Some(_))
    ));
}

#[test]
fn folder_size_uses_usage_rules_and_skips_network_roots() {
    let mut f = fixture();
    let dir = f.dir("folder");
    let file = f.file("folder/sub/file", "12345");
    fs::hard_link(file, f.p("folder/duplicate")).unwrap();
    std::os::unix::fs::symlink("sub", f.p("folder/link")).unwrap();
    let local = "1 0 0:1 / / rw - ext4 fake rw\n";
    f.state.mount_override = Some(Arc::from(local));
    let job = JobHandle::silent();
    assert_eq!(f.state.folder_size(&dir, &job).unwrap(), Some((8, false)));
    f.file("folder/sub/dead mount/remote", "ignored");
    f.state.mount_override = Some(Arc::from(format!(
        "{local}2 1 0:2 / {dir}/sub/dead\\040mount rw - nfs fake rw\n"
    )));
    assert_eq!(f.state.folder_size(&dir, &job).unwrap(), Some((8, true)));
    f.state.mount_override = Some(Arc::from(format!(
        "{local}2 1 0:2 / {dir} rw - nfs fake rw\n"
    )));
    assert_eq!(f.state.folder_size(&dir, &job).unwrap(), None);
    f.state.mount_override = Some(Arc::from(local));
    job.cancel();
    assert_eq!(f.state.folder_size(&dir, &job).unwrap(), None);
}

#[test]
fn folder_size_counts_what_scans_exclude() {
    let mut f = fixture();
    let dir = f.dir("folder");
    f.file("folder/plain", "1");
    f.file("folder/node_modules/x", "22");
    f.file("folder/repo/.git/HEAD", "333");
    f.file("folder/.gitignore", "ignored\n");
    f.file("folder/ignored", "4444");
    f.state.mount_override = Some(Arc::from("1 0 0:1 / / rw - ext4 fake rw\n"));
    let job = JobHandle::silent();
    assert_eq!(f.state.folder_size(&dir, &job).unwrap(), Some((18, false)));
    let modules = f.p("folder/node_modules");
    assert_eq!(
        f.state.folder_size(&modules, &job).unwrap(),
        Some((2, false))
    );
}

#[test]
fn folder_size_cancel_may_overtake_the_start() {
    let f = fixture();
    f.state.folder_size_cancel(1);
    assert!(f.state.folder_size_begin(1).unwrap().is_none());
    let job = f.state.folder_size_begin(2).unwrap().unwrap();
    assert!(f.state.folder_size_begin(3).is_err());
    f.state.folder_size_cancel(2);
    assert!(job.is_cancelled());
    f.state.folder_size_end();
    assert!(f.state.folder_size_begin(3).unwrap().is_some());
}

#[test]
fn only_a_gvfs_phone_mount_has_no_trash() {
    let runtime = Path::new("/run/user/1000");
    let on = |p: &str| super::on_phone(Path::new(p), runtime);
    assert!(on("/run/user/1000/gvfs/mtp:host=Phone/Storage/a.txt"));
    assert!(!on("/home/u/backup/gvfs/mtp:host=Phone/a.txt"));
    assert!(!on("/run/user/1000/gvfs/smb-share:server=nas/mtp:host=x"));
}
