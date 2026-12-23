//! Moving and undoing against real servers (never run by plain `cargo test`). Each test needs
//! `host:port:user:pass:workdir` (SMB: `workdir` = `/share/folder`) in its variable; the folder
//! must exist, be empty and hold nothing of value.
//! Run with `cargo test -p dualfile-remote -- --ignored on_a_real`.
//! The `one_folder` tests also need the local path of the same `workdir` (a mount of the share,
//! or the folder a local test server serves) in `DUALFILE_SAME_FOLDER`.
use crate::manager::{ConnectionInfo, ConnectionManager, ManagerConfig, SuppaConnector};
use crate::profile::{FtpProfile, SftpAuth, SftpProfile, TlsMode, WebdavProfile};
use crate::russh_transport::RusshConnector;
use crate::secret::Secret;
use crate::trust::{ConfirmTrust, MemoryPins, TrustDecision, TrustRequest};
use dualfile_core::ops::{self, JobHandle, OpReport};
use dualfile_core::undo::{RemoteLocation, RemoteOperation, UndoError, UndoJournal};
use dualfile_core::vfs::{LocalVfs, VPath, Vfs, WriteMode};
use dualfile_core::{Error, VfsRouter};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type Manager = ConnectionManager<SuppaConnector, RusshConnector>;

struct Yes;
impl ConfirmTrust for Yes {
    fn confirm(&self, _: &TrustRequest) -> TrustDecision {
        TrustDecision::TrustAlways
    }
}

struct Spec {
    host: String,
    port: u16,
    user: String,
    pass: Secret,
    work: String,
}
fn spec(variable: &str) -> Spec {
    let text = std::env::var(variable).expect(variable);
    let parts: Vec<&str> = text.splitn(5, ':').collect();
    let [host, port, user, pass, work] = parts[..] else {
        panic!("host:port:user:pass:workdir")
    };
    Spec {
        host: host.into(),
        port: port.parse().unwrap(),
        user: user.into(),
        pass: Secret::new(pass),
        work: work.into(),
    }
}
fn connect<E: std::fmt::Debug>(
    open: impl FnOnce(&Manager) -> Result<ConnectionInfo, E>,
) -> (Manager, Arc<dyn Vfs>, ConnectionInfo) {
    let router = Arc::new(VfsRouter::new());
    let manager = ConnectionManager::with_sftp(
        SuppaConnector::default(),
        RusshConnector,
        router.clone(),
        Arc::new(MemoryPins::new()),
        ManagerConfig::default(),
    );
    let info = open(&manager).unwrap();
    let vfs = router.vfs_for(&info.root).unwrap();
    (manager, vfs, info)
}

fn old_time() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_500_000_000)
}
fn local(path: &Path) -> VPath {
    VPath::local(path).unwrap()
}
fn write_old(path: &Path, data: &[u8]) {
    std::fs::write(path, data).unwrap();
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(old_time()).unwrap();
}
fn overwrite(vfs: &dyn Vfs, path: &VPath, data: &[u8]) {
    // Not every server replaces a file, so it is removed first.
    vfs.remove_permanent(path).unwrap();
    let mut writer = vfs.create_write(path, WriteMode::NoReplace).unwrap();
    writer.write_all(data).unwrap();
    writer.commit().unwrap();
}
fn move_(sv: &dyn Vfs, source: &VPath, dv: &dyn Vfs, target: &VPath) -> OpReport {
    let sources = std::slice::from_ref(source);
    ops::move_(sv, sources, dv, target, None, &JobHandle::silent())
}

/// `undo`: uploads can be undone. `wait`: how long until the server vouches for a new file.
fn exercise(vfs: &dyn Vfs, info: &ConnectionInfo, undo: bool, wait: Duration) {
    let work = &info.root;
    let tmp = tempfile::tempdir().unwrap();
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(tree.join("sub")).unwrap();
    write_old(&tree.join("a b"), b"alpha");
    write_old(&tree.join("sub/big"), &vec![7; 3_000_000]);

    // Up: the source goes, the copy is complete.
    let report = move_(&LocalVfs, &local(&tree), vfs, work);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(report.warnings.is_empty(), "{:?}", report.warnings);
    assert!(!tree.exists());
    let remote_tree = work.join("tree").unwrap();
    let remote_a = remote_tree.join("a b").unwrap();
    let entry = vfs.stat_fresh(&remote_a).unwrap();
    assert_eq!(entry.size, 5);
    if undo {
        assert_eq!(entry.modified, Some(old_time()), "own time on the server");
    }

    // Down: every file goes, folders stay on WebDAV only.
    std::thread::sleep(wait);
    let back = tmp.path().join("back");
    std::fs::create_dir(&back).unwrap();
    let report = move_(vfs, &remote_tree, &LocalVfs, &local(&back));
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(std::fs::read(back.join("tree/a b")).unwrap(), b"alpha");
    assert_eq!(
        std::fs::metadata(back.join("tree/sub/big")).unwrap().len(),
        3_000_000
    );
    assert!(matches!(vfs.stat_fresh(&remote_a), Err(Error::NotFound(_))));
    let webdav = work.scheme() == dualfile_core::vfs::Scheme::Webdav;
    assert_eq!(vfs.stat_fresh(&remote_tree).is_ok(), webdav);
    assert_eq!(!report.warnings.is_empty(), webdav);

    // Undo of an upload: only with proof, never a foreign file of the same size.
    let up = tmp.path().join("up");
    write_old(&up, b"mine");
    let target = work.join("up").unwrap();
    let journal = UndoJournal::new();
    let record = || {
        let sources = [local(&up)];
        let job = JobHandle::silent();
        // Read back, as the default setting does on servers; otherwise there is no proof.
        let mode = ops::VerifyMode::Sha256;
        let report = ops::copy_verified(&LocalVfs, &sources, vfs, work, None, &job, mode);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let place = RemoteLocation {
            profile_id: "p".into(),
            name: "it".into(),
            root: work.clone(),
        };
        let created = RemoteOperation::Copy(&report.remote_created);
        journal.record_remote(place, vfs, created).unwrap().unwrap()
    };
    let id = record();
    if undo {
        assert_eq!(journal.list()[0].blocked, None);
        overwrite(vfs, &target, b"else");
        let report = journal.undo(id, vfs, &JobHandle::silent()).unwrap();
        assert_eq!(report.failed[0].1, UndoError::Changed);
        assert!(vfs.stat_fresh(&target).is_ok());
        vfs.remove_permanent(&target).unwrap();
        let id = record();
        let report = journal.undo(id, vfs, &JobHandle::silent()).unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(matches!(vfs.stat_fresh(&target), Err(Error::NotFound(_))));
    } else {
        assert_eq!(journal.list()[0].blocked, Some(UndoError::NoRevision));
        vfs.remove_permanent(&target).unwrap();
    }
}

#[test]
#[ignore = "needs a real WebDAV server, see DUALFILE_WEBDAV_SAFE"]
fn webdav_moves_on_a_real_server() {
    let s = spec("DUALFILE_WEBDAV_SAFE");
    let (_manager, vfs, info) = connect(|m| {
        let profile = WebdavProfile {
            name: "it".into(),
            host: s.host,
            port: s.port,
            user: s.user,
            base_path: s.work,
            start_folder: None,
            tls: false,
            allow_plaintext: true,
        };
        m.connect_webdav(profile, s.pass, Arc::new(Yes))
    });
    exercise(&*vfs, &info, false, Duration::from_secs(3));

    // The server itself refuses to delete anything but the revision that was read.
    let file = info.root.join("revision").unwrap();
    let mut writer = vfs.create_write(&file, WriteMode::NoReplace).unwrap();
    writer.write_all(b"one").unwrap();
    writer.commit().unwrap();
    println!("etag right after PUT: {:?}", vfs.revision(&file));
    std::thread::sleep(Duration::from_secs(3));
    let read = vfs.revision(&file).unwrap().unwrap();
    println!("etag later: {read}");
    overwrite(&*vfs, &file, b"two");
    std::thread::sleep(Duration::from_secs(3));
    let refused = vfs.remove_unchanged(&file, &read);
    assert!(
        matches!(refused, Err(Error::SourceRetained(_))),
        "{refused:?}"
    );
    let now = vfs.revision(&file).unwrap().unwrap();
    assert_ne!(now, read);
    vfs.remove_unchanged(&file, &now).unwrap();
    assert!(matches!(vfs.stat_fresh(&file), Err(Error::NotFound(_))));
}

#[test]
#[ignore = "needs a real SMB server, see DUALFILE_SMB_SAFE"]
fn smb_moves_on_a_real_server() {
    let s = spec("DUALFILE_SMB_SAFE");
    let (_manager, vfs, info) = connect(|m| {
        let profile = crate::smb::SmbProfile {
            name: "it".into(),
            host: s.host,
            port: s.port,
            user: s.user,
            domain: "WORKGROUP".into(),
            share: String::new(),
            guest: false,
            start_folder: Some(s.work),
        };
        m.connect_smb(profile, s.pass)
    });
    exercise(&*vfs, &info, true, Duration::ZERO);
}

#[test]
#[ignore = "needs a real SFTP server, see DUALFILE_SFTP_SAFE"]
fn sftp_moves_on_a_real_server() {
    let s = spec("DUALFILE_SFTP_SAFE");
    let (_manager, vfs, info) = connect(|m| {
        let profile = SftpProfile {
            transport: crate::profile::SshTransport::Builtin,
            name: "it".into(),
            host: s.host,
            port: s.port,
            user: s.user,
            auth: SftpAuth::Password,
            start_folder: Some(s.work),
        };
        m.connect_sftp(profile, s.pass, Arc::new(Yes))
    });
    exercise(&*vfs, &info, true, Duration::ZERO);
}

#[test]
#[ignore = "needs a real FTP server, see DUALFILE_FTP_SAFE"]
fn ftp_moves_on_a_real_server() {
    let s = spec("DUALFILE_FTP_SAFE");
    let (_manager, vfs, info) = connect(|m| {
        let profile = FtpProfile {
            name: "it".into(),
            host: s.host,
            port: s.port,
            user: s.user,
            tls: TlsMode::None,
            allow_plaintext: true,
            start_folder: Some(s.work),
        };
        m.connect(profile, s.pass, Arc::new(Yes))
    });
    exercise(&*vfs, &info, false, Duration::ZERO);
}

// ------------------------------------------------- one folder reached in two ways (#154)

struct ReplaceAll;
impl ops::ConflictResolver for ReplaceAll {
    fn resolve(&self, _: &ops::Conflict) -> ops::Resolution {
        ops::Resolution::OverwriteAll
    }
}

/// `work` on the server and `mount` are the same folder. Moving or copying a file onto
/// itself with "replace" must leave it alone, whichever way it goes; a file from elsewhere
/// is still replaced, and no helper file stays behind.
fn one_folder(vfs: &dyn Vfs, second: &dyn Vfs, work: &VPath, work_again: &VPath, wait: Duration) {
    let mount = std::path::PathBuf::from(std::env::var("DUALFILE_SAME_FOLDER").unwrap());
    let job = JobHandle::silent();
    let names = || {
        let mut names: Vec<_> = std::fs::read_dir(&mount)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(), [""; 0], "the folder must be empty");
    let file = mount.join("only.txt");
    write_old(&file, b"the only version");
    std::thread::sleep(wait);
    let on_server = work.join("only.txt").unwrap();
    assert_eq!(
        vfs.stat_fresh(&on_server).unwrap().size,
        16,
        "not one folder"
    );
    let here = local(&mount);
    let check = |what: &str, report: OpReport| {
        let content = std::fs::read(&file).ok();
        println!(
            "{what}: {:?} {:?}",
            content.as_ref().map(Vec::len),
            report.failed
        );
        assert_eq!(content.as_deref(), Some(&b"the only version"[..]), "{what}");
        assert!(
            matches!(report.failed[..], [(_, Error::SameEntry)]),
            "{what}"
        );
        assert_eq!(names(), ["only.txt"], "{what}");
    };
    let all = Some(&ReplaceAll as &dyn ops::ConflictResolver);
    let from_server = std::slice::from_ref(&on_server);
    let from_here = [local(&file)];
    check(
        "copy, server to local",
        ops::copy(vfs, from_server, &LocalVfs, &here, all, &job),
    );
    check(
        "copy, local to server",
        ops::copy(&LocalVfs, &from_here, vfs, work, all, &job),
    );
    check(
        "copy, server to server",
        ops::copy(vfs, from_server, second, work_again, all, &job),
    );
    check(
        "move, server to local",
        ops::move_(vfs, from_server, &LocalVfs, &here, all, &job),
    );
    check(
        "move, local to server",
        ops::move_(&LocalVfs, &from_here, vfs, work, all, &job),
    );
    check(
        "move, server to server",
        ops::move_(vfs, from_server, second, work_again, all, &job),
    );

    // An empty folder met through both ways is merged without a file to refuse; it stays.
    let empty = mount.join("empty");
    std::fs::create_dir(&empty).unwrap();
    std::thread::sleep(wait);
    let folder = [work.join("empty").unwrap()];
    for (what, report) in [
        (
            "server to local",
            ops::move_(vfs, &folder, &LocalVfs, &here, all, &job),
        ),
        (
            "local to server",
            ops::move_(&LocalVfs, &[local(&empty)], vfs, work, all, &job),
        ),
        (
            "server to server",
            ops::move_(vfs, &folder, second, work_again, all, &job),
        ),
    ] {
        println!(
            "empty folder, {what}: {} {:?}",
            empty.is_dir(),
            report.failed
        );
        assert!(empty.is_dir(), "empty folder, {what}");
        assert!(
            matches!(report.failed[..], [(_, Error::SameEntry)]),
            "{what}"
        );
    }
    std::fs::remove_dir(&empty).unwrap();
    std::thread::sleep(wait);
    assert_eq!(names(), ["only.txt"]);

    // From another folder the file is replaced as before, in both directions.
    let tmp = tempfile::tempdir().unwrap();
    let other = tmp.path().join("only.txt");
    write_old(&other, b"newer");
    let report = ops::move_(&LocalVfs, &[local(&other)], vfs, work, all, &job);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!other.exists());
    std::thread::sleep(wait);
    assert_eq!(std::fs::read(&file).unwrap(), b"newer");
    write_old(&other, b"older one");
    let report = ops::move_(vfs, from_server, &LocalVfs, &local(tmp.path()), all, &job);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(std::fs::read(&other).unwrap(), b"newer");
    assert_eq!(names(), [""; 0], "moved away, and no helper file left");
}

#[test]
#[ignore = "needs a real SFTP server and DUALFILE_SAME_FOLDER"]
fn sftp_one_folder_on_a_real_server() {
    let open = || {
        let s = spec("DUALFILE_SFTP_SAFE");
        connect(|m| {
            let profile = SftpProfile {
                transport: crate::profile::SshTransport::Builtin,
                name: "it".into(),
                host: s.host,
                port: s.port,
                user: s.user,
                auth: SftpAuth::Password,
                start_folder: Some(s.work),
            };
            m.connect_sftp(profile, s.pass, Arc::new(Yes))
        })
    };
    let ((_m1, a, first), (_m2, b, second)) = (open(), open());
    one_folder(&*a, &*b, &first.root, &second.root, Duration::ZERO);
}

#[test]
#[ignore = "needs a real FTP server and DUALFILE_SAME_FOLDER"]
fn ftp_one_folder_on_a_real_server() {
    let open = || {
        let s = spec("DUALFILE_FTP_SAFE");
        connect(|m| {
            let profile = FtpProfile {
                name: "it".into(),
                host: s.host,
                port: s.port,
                user: s.user,
                tls: TlsMode::None,
                allow_plaintext: true,
                start_folder: Some(s.work),
            };
            m.connect(profile, s.pass, Arc::new(Yes))
        })
    };
    let ((_m1, a, first), (_m2, b, second)) = (open(), open());
    one_folder(&*a, &*b, &first.root, &second.root, Duration::ZERO);
}

#[test]
#[ignore = "needs a real WebDAV server and DUALFILE_SAME_FOLDER"]
fn webdav_one_folder_on_a_real_server() {
    let open = || {
        let s = spec("DUALFILE_WEBDAV_SAFE");
        connect(|m| {
            let profile = WebdavProfile {
                name: "it".into(),
                host: s.host,
                port: s.port,
                user: s.user,
                base_path: s.work,
                start_folder: None,
                tls: false,
                allow_plaintext: true,
            };
            m.connect_webdav(profile, s.pass, Arc::new(Yes))
        })
    };
    let ((_m1, a, first), (_m2, b, second)) = (open(), open());
    one_folder(&*a, &*b, &first.root, &second.root, Duration::from_secs(3));
}

#[test]
#[ignore = "needs a real SMB server and DUALFILE_SAME_FOLDER"]
fn smb_one_folder_on_a_real_server() {
    let open = || {
        let s = spec("DUALFILE_SMB_SAFE");
        connect(|m| {
            let profile = crate::smb::SmbProfile {
                name: "it".into(),
                host: s.host,
                port: s.port,
                user: s.user,
                domain: "WORKGROUP".into(),
                share: String::new(),
                guest: false,
                start_folder: Some(s.work),
            };
            m.connect_smb(profile, s.pass)
        })
    };
    let ((_m1, a, first), (_m2, b, second)) = (open(), open());
    one_folder(&*a, &*b, &first.root, &second.root, Duration::ZERO);
}
