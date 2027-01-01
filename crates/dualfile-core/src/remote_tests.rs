//! Tests for the server-facing parts of the core: location format, router registration,
//! resumable copies, cross-back-end moves and delete plans, all against an in-memory fake
//! server back end (no network).

use crate::error::{Error, Result};
use crate::ops::{self, Conflict, ConflictResolver, JobHandle, Resolution};
use crate::resume::{ResumableWrite, SourceIdentity};
use crate::router::VfsRouter;
use crate::vfs::{
    format_ipc_path, parse_ipc_path, Caps, Entry, EntryKind, ReplaceMode, Scheme, VPath, Vfs,
    WriteFinish, WriteMode,
};
use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone)]
enum Node {
    Dir,
    File(Vec<u8>, SystemTime),
}

#[derive(Default)]
struct State {
    nodes: BTreeMap<String, Node>,
    /// path -> (source identity, bytes) of an unfinished resumable upload
    parts: HashMap<String, (SourceIdentity, Vec<u8>)>,
    /// abort writers after this many bytes (simulates a lost connection)
    fail_after: Option<usize>,
    /// remember what happened
    resumed_from: Vec<u64>,
    /// pretend the stored file is one byte shorter than what was written
    truncate_on_commit: bool,
    /// a file that "another client" creates right before the next commit
    inject_before_commit: Option<(String, Vec<u8>)>,
}

/// A fake server connection kept in memory.
pub struct MemServer {
    scheme: Scheme,
    id: String,
    state: Arc<Mutex<State>>,
}

impl MemServer {
    pub fn new(scheme: Scheme, id: &str) -> Arc<Self> {
        let mut state = State::default();
        state.nodes.insert("/".into(), Node::Dir);
        Arc::new(Self {
            scheme,
            id: id.into(),
            state: Arc::new(Mutex::new(state)),
        })
    }
    pub fn put(&self, path: &str, data: &[u8], secs: u64) {
        self.state.lock().unwrap().nodes.insert(
            path.into(),
            Node::File(data.to_vec(), UNIX_EPOCH + Duration::from_secs(secs)),
        );
    }
    pub fn dir(&self, path: &str) {
        self.state
            .lock()
            .unwrap()
            .nodes
            .insert(path.into(), Node::Dir);
    }
    fn get(&self, path: &str) -> Option<Vec<u8>> {
        match self.state.lock().unwrap().nodes.get(path) {
            Some(Node::File(data, _)) => Some(data.clone()),
            _ => None,
        }
    }
    fn has(&self, path: &str) -> bool {
        self.state.lock().unwrap().nodes.contains_key(path)
    }
    pub fn vp(&self, path: &str) -> VPath {
        match self.scheme {
            Scheme::Plugin => VPath::plugin(&self.id, path).unwrap(),
            Scheme::Sftp => VPath::sftp(&self.id, path).unwrap(),
            _ => VPath::ftp(&self.id, path).unwrap(),
        }
    }
    fn entry(name: &str, node: &Node) -> Entry {
        let (kind, size, modified) = match node {
            Node::Dir => (EntryKind::Dir, 0, None),
            Node::File(data, time) => (EntryKind::File, data.len() as u64, Some(*time)),
        };
        Entry {
            uid: None,
            gid: None,
            name: name.into(),
            kind,
            size,
            modified,
            mode: None,
            hidden: false,
            link_target: None,
            broken_link: false,
            target_kind: None,
            error: None,
        }
    }
}

struct MemWrite {
    state: Arc<Mutex<State>>,
    target: String,
    mode: WriteMode,
    data: Vec<u8>,
    /// resumable: write straight into `parts`
    part_key: Option<String>,
    done: bool,
}

impl Write for MemWrite {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut state = self.state.lock().unwrap();
        if let Some(limit) = state.fail_after {
            let have = match &self.part_key {
                Some(key) => state.parts[key].1.len(),
                None => self.data.len(),
            };
            if have >= limit {
                return Err(std::io::Error::other("connection lost"));
            }
            let room = limit - have;
            let take = buf.len().min(room);
            match &self.part_key {
                Some(key) => state
                    .parts
                    .get_mut(key)
                    .unwrap()
                    .1
                    .extend_from_slice(&buf[..take]),
                None => self.data.extend_from_slice(&buf[..take]),
            }
            return Ok(take.max(1).min(buf.len()));
        }
        match &self.part_key {
            Some(key) => state.parts.get_mut(key).unwrap().1.extend_from_slice(buf),
            None => self.data.extend_from_slice(buf),
        }
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl WriteFinish for MemWrite {
    fn commit(&mut self) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if let Some((path, data)) = state.inject_before_commit.take() {
            state
                .nodes
                .insert(path, Node::File(data, SystemTime::now()));
        }
        let mut data = match &self.part_key {
            Some(key) => state.parts[key].1.clone(),
            None => std::mem::take(&mut self.data),
        };
        if state.truncate_on_commit {
            data.pop();
        }
        if self.mode == WriteMode::NoReplace && state.nodes.contains_key(&self.target) {
            return Err(Error::Exists(self.target.clone().into()));
        }
        state
            .nodes
            .insert(self.target.clone(), Node::File(data, SystemTime::now()));
        if let Some(key) = &self.part_key {
            state.parts.remove(key);
        }
        self.done = true;
        Ok(())
    }
}

impl Vfs for MemServer {
    fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
        let state = self.state.lock().unwrap();
        let base = p.path().to_string_lossy().into_owned();
        let prefix = if base == "/" {
            "/".to_owned()
        } else {
            format!("{base}/")
        };
        match state.nodes.get(&base) {
            None => return Err(Error::NotFound(p.path().into())),
            Some(Node::File(..)) => return Err(Error::NotADirectory(p.path().into())),
            Some(Node::Dir) => {}
        }
        Ok(state
            .nodes
            .iter()
            .filter_map(|(path, node)| {
                let rest = path.strip_prefix(&prefix)?;
                (!rest.is_empty() && !rest.contains('/')).then(|| Self::entry(rest, node))
            })
            .collect())
    }
    fn stat(&self, p: &VPath) -> Result<Entry> {
        let state = self.state.lock().unwrap();
        let key = p.path().to_string_lossy().into_owned();
        let node = state
            .nodes
            .get(&key)
            .ok_or_else(|| Error::NotFound(p.path().into()))?;
        Ok(Self::entry(
            p.path().file_name().and_then(|n| n.to_str()).unwrap_or("/"),
            node,
        ))
    }
    fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
        match self
            .state
            .lock()
            .unwrap()
            .nodes
            .get(&*p.path().to_string_lossy())
        {
            Some(Node::File(data, _)) => Ok(Box::new(Cursor::new(data.clone()))),
            Some(Node::Dir) => Err(Error::IsADirectory(p.path().into())),
            None => Err(Error::NotFound(p.path().into())),
        }
    }
    fn create_write(&self, p: &VPath, mode: WriteMode) -> Result<Box<dyn WriteFinish>> {
        Ok(Box::new(MemWrite {
            state: self.state.clone(),
            target: p.path().to_string_lossy().into_owned(),
            mode,
            data: Vec::new(),
            part_key: None,
            done: false,
        }))
    }
    fn create_write_resumable(
        &self,
        p: &VPath,
        expected_source: SourceIdentity,
    ) -> Result<ResumableWrite> {
        let key = format!("{}.dualfile-part", p.path().display());
        let mut state = self.state.lock().unwrap();
        let (existing, matches) = match state.parts.get(&key) {
            Some((identity, data)) if *identity == expected_source => (data.len() as u64, true),
            _ => (0, false),
        };
        if !matches {
            state
                .parts
                .insert(key.clone(), (expected_source, Vec::new()));
        }
        state.resumed_from.push(existing);
        drop(state);
        Ok(ResumableWrite {
            existing_len: existing,
            identity_matches: matches,
            writer: Box::new(MemWrite {
                state: self.state.clone(),
                target: p.path().to_string_lossy().into_owned(),
                mode: WriteMode::NoReplace,
                data: Vec::new(),
                part_key: Some(key),
                done: false,
            }),
        })
    }
    fn mkdir(&self, p: &VPath) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        let key = p.path().to_string_lossy().into_owned();
        if state.nodes.contains_key(&key) {
            return Err(Error::Exists(p.path().into()));
        }
        state.nodes.insert(key, Node::Dir);
        Ok(())
    }
    fn rename(&self, from: &VPath, to: &VPath, mode: ReplaceMode) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        let (a, b) = (
            from.path().to_string_lossy().into_owned(),
            to.path().to_string_lossy().into_owned(),
        );
        if mode == ReplaceMode::NoReplace && state.nodes.contains_key(&b) {
            return Err(Error::Exists(to.path().into()));
        }
        let node = state
            .nodes
            .remove(&a)
            .ok_or_else(|| Error::NotFound(from.path().into()))?;
        state.nodes.insert(b, node);
        Ok(())
    }
    fn read_link(&self, _: &VPath) -> Result<String> {
        Err(Error::Unsupported("Links"))
    }
    fn create_symlink(&self, _: &str, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("Links"))
    }
    fn trash(&self, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("Papierkorb"))
    }
    fn remove_permanent(&self, p: &VPath) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        let key = p.path().to_string_lossy().into_owned();
        let prefix = format!("{key}/");
        if state.nodes.keys().any(|other| other.starts_with(&prefix)) {
            return Err(Error::DirectoryNotEmpty(p.path().into()));
        }
        state
            .nodes
            .remove(&key)
            .map(|_| ())
            .ok_or_else(|| Error::NotFound(p.path().into()))
    }
    fn capabilities(&self) -> Caps {
        Caps {
            can_trash: false,
            can_rename_in_place: true,
        }
    }
    fn remote_endpoint(&self) -> Option<(Scheme, &str)> {
        Some((self.scheme, &self.id))
    }
}

fn local_dir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn lp(path: &std::path::Path) -> VPath {
    VPath::local(path).unwrap()
}

struct Choose(Resolution);
impl ConflictResolver for Choose {
    fn resolve(&self, _: &Conflict) -> Resolution {
        self.0
    }
}

// ---------------------------------------------------------------------------- location format

#[test]
fn server_locations_roundtrip_through_the_ipc_format() {
    let cases = [
        (
            VPath::ftp("srv-1", "/a/b c/d.txt").unwrap(),
            "ftp:srv-1!/a/b c/d.txt",
        ),
        (VPath::sftp("x", "/").unwrap(), "sftp:x!/"),
        // `!` and `%` in names are taken literally; the first `!` ends the id
        (
            VPath::ftp("a1", "/we!rd/100%25").unwrap(),
            "ftp:a1!/we!rd/100%25",
        ),
    ];
    for (path, text) in cases {
        assert_eq!(format_ipc_path(&path), text);
        let parsed = parse_ipc_path(text).unwrap();
        assert_eq!(parsed, path);
        assert_eq!(parsed.conn_id(), path.conn_id());
        assert!(parsed.scheme().is_remote());
        assert!(parsed.outer().is_none());
    }
    assert_eq!(
        VPath::ftp("a", "//x///y/").unwrap().path().to_str(),
        Some("/x/y")
    );
}

#[test]
fn forged_server_locations_are_rejected() {
    let too_long_id = "a".repeat(33);
    let long_name = format!("ftp:a!/{}", "n".repeat(256));
    let deep = format!("ftp:a!{}", "/d".repeat(129));
    let long_path = format!("ftp:a!/{}", vec!["n".repeat(200); 25].join("/"));
    let bad = [
        "ftp:",
        "ftp:abc",
        "ftp:!/x",
        "ftp:ABC!/x",
        "ftp:a_b!/x",
        "ftp:a b!/x",
        "ftp:ab%21!/x",
        "ftp:a\0b!/x",
        "ftp:a!x",
        "ftp:a!",
        "ftp:a!/a/../b",
        "ftp:a!/./b",
        "ftp:a!/a\0b",
        "ftp:a!/a\\b",
        "ftp:a!/a\nRETR /etc/passwd",
        "ftp:a!/a\rb",
        "ftp:a!/a\x1bb",
        "ftp:a!/a\x7fb",
        "sftp:a!/../x",
        "sftp:A!/x",
        &too_long_id_path(&too_long_id),
        &long_name,
        &deep,
        &long_path,
        // an archive cannot live on a server
        "archive:ftp:a!%21/x.zip!/inner",
    ];
    for text in bad {
        assert!(parse_ipc_path(text).is_err(), "must be rejected: {text:?}");
    }
    assert!(VPath::ftp(&"a".repeat(32), "/x").is_ok());
    assert!(VPath::ftp("", "/x").is_err());
    assert!(VPath::archive(VPath::ftp("a", "/x.zip").unwrap(), "/y").is_err());
    // joining a name with a separator or control character fails, too
    let base = VPath::ftp("a", "/").unwrap();
    assert!(base.join("a/b").is_err());
    assert!(base.join("a\nb").is_err());
    assert!(base.join("..").is_err());
    assert_eq!(base.join("ok").unwrap().conn_id(), Some("a"));
    assert_eq!(base.join("ok").unwrap().parent().unwrap(), base);
    assert_eq!(
        base.join("ok")
            .unwrap()
            .sibling("zz")
            .unwrap()
            .path()
            .to_str(),
        Some("/zz")
    );
}

fn too_long_id_path(id: &str) -> String {
    format!("ftp:{id}!/x")
}

#[test]
fn server_and_local_locations_never_compare_equal() {
    let remote = VPath::ftp("a", "/tmp").unwrap();
    let other = VPath::ftp("b", "/tmp").unwrap();
    let sftp = VPath::sftp("a", "/tmp").unwrap();
    let local = VPath::local("/tmp").unwrap();
    assert_ne!(remote, local);
    assert_ne!(remote, other);
    assert_ne!(remote, sftp);
}

// ---------------------------------------------------------------------------- router

#[test]
fn router_dispatches_by_scheme_and_connection_and_reports_disconnected() {
    let router = VfsRouter::new();
    let one = MemServer::new(Scheme::Ftp, "one");
    let two = MemServer::new(Scheme::Sftp, "two");
    router.register_remote("one", one.clone()).unwrap();
    router.register_remote("two", two.clone()).unwrap();
    assert_eq!(router.remote_ids(), ["one", "two"]);
    let a = router.vfs_for(&VPath::ftp("one", "/x").unwrap()).unwrap();
    assert_eq!(a.remote_endpoint(), Some((Scheme::Ftp, "one")));
    assert!(!a.is_local());
    let b = router.vfs_for(&VPath::sftp("two", "/x").unwrap()).unwrap();
    assert_eq!(b.remote_endpoint(), Some((Scheme::Sftp, "two")));
    // wrong scheme for an id, unknown id: Disconnected, never another back end
    assert!(matches!(
        router.vfs_for(&VPath::sftp("one", "/x").unwrap()),
        Err(Error::Disconnected)
    ));
    assert!(matches!(
        router.vfs_for(&VPath::ftp("nope", "/x").unwrap()),
        Err(Error::Disconnected)
    ));
    // local paths are unaffected
    assert!(router
        .vfs_for(&VPath::local("/tmp").unwrap())
        .unwrap()
        .is_local());
    // after unregistering, the location is disconnected at once
    assert!(router.unregister("one").is_some());
    assert!(router.unregister("one").is_none());
    assert!(matches!(
        router.vfs_for(&VPath::ftp("one", "/x").unwrap()),
        Err(Error::Disconnected)
    ));
    assert!(router.vfs_for(&VPath::sftp("two", "/x").unwrap()).is_ok());
}

#[test]
fn router_refuses_bad_or_duplicate_registrations() {
    let router = VfsRouter::new();
    let server = MemServer::new(Scheme::Ftp, "abc");
    assert!(router.register_remote("ABC", server.clone()).is_err());
    assert!(router.register_remote("", server.clone()).is_err());
    // the back end must serve exactly the id it is registered under
    assert!(router.register_remote("other", server.clone()).is_err());
    // the local file system is no server back end
    assert!(router
        .register_remote("abc", Arc::new(crate::vfs::LocalVfs))
        .is_err());
    router.register_remote("abc", server.clone()).unwrap();
    assert!(router
        .register_remote("abc", MemServer::new(Scheme::Ftp, "abc"))
        .is_err());
    // the original is still in place
    let vfs = router.vfs_for(&VPath::ftp("abc", "/").unwrap()).unwrap();
    assert!(Arc::ptr_eq(&vfs, &(server as Arc<dyn Vfs>)));
}

#[test]
fn open_path_without_registered_connections_is_disconnected() {
    assert!(matches!(
        crate::open_path(&VPath::ftp("never-registered", "/").unwrap()),
        Err(Error::Disconnected)
    ));
}

/// In a child process: the umask belongs to the whole process.
#[test]
fn new_entries_without_a_source_mode_follow_the_umask() {
    use std::os::unix::fs::PermissionsExt;
    const CHILD: &str = "DUALFILE_TEST_UMASK_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "remote_tests::new_entries_without_a_source_mode_follow_the_umask",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    let server = MemServer::new(Scheme::Sftp, "umask");
    server.dir("/d");
    server.put("/d/f", b"x", 1);
    for (umask, dir, file) in [
        (0o022, 0o755, 0o644),
        (0o002, 0o775, 0o664),
        (0o077, 0o700, 0o600),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let at = VPath::local(tmp.path()).unwrap();
        unsafe { libc::umask(umask) };
        let local = crate::vfs::LocalVfs;
        let report = ops::copy(
            &*server,
            &[server.vp("/d")],
            &local,
            &at,
            None,
            &JobHandle::silent(),
        );
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        ops::make_file(&local, &at, "new").unwrap();
        for (name, expected) in [("d", dir), ("d/f", file), ("new", file)] {
            let meta = std::fs::metadata(tmp.path().join(name)).unwrap();
            assert_eq!(
                meta.permissions().mode() & 0o777,
                expected,
                "{name}, umask {umask:03o}"
            );
        }
    }
}

// ---------------------------------------------------------------------------- copy / resume

fn copy_one(
    sv: &dyn Vfs,
    src: &VPath,
    dv: &dyn Vfs,
    dst_dir: &VPath,
    resolver: Option<&dyn ConflictResolver>,
) -> ops::OpReport {
    ops::copy(
        sv,
        std::slice::from_ref(src),
        dv,
        dst_dir,
        resolver,
        &JobHandle::silent(),
    )
}

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i % 251) as u8).collect()
}

#[test]
fn upload_and_download_roundtrip_with_size_check() {
    let tmp = local_dir();
    let data = payload(3_000_000);
    std::fs::write(tmp.path().join("f.bin"), &data).unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.dir("/in");
    let report = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&tmp.path().join("f.bin")),
        &*server,
        &server.vp("/in"),
        None,
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(server.get("/in/f.bin").unwrap(), data);
    assert!(server.state.lock().unwrap().parts.is_empty());
    // and back down into a new local folder
    let out = tmp.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let report = copy_one(
        &*server,
        &server.vp("/in/f.bin"),
        &crate::vfs::LocalVfs,
        &lp(&out),
        None,
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(std::fs::read(out.join("f.bin")).unwrap(), data);
}

#[test]
fn aborted_upload_is_continued_from_the_partial_file() {
    let tmp = local_dir();
    let data = payload(2_500_000);
    let file = tmp.path().join("big.bin");
    std::fs::write(&file, &data).unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.dir("/in");
    server.state.lock().unwrap().fail_after = Some(1_000_000);
    let first = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &server.vp("/in"),
        None,
    );
    assert_eq!(first.failed.len(), 1, "the lost connection is reported");
    assert!(
        !server.has("/in/big.bin"),
        "no half file under the final name"
    );
    assert_eq!(
        server.state.lock().unwrap().parts.len(),
        1,
        "partial file kept"
    );
    // second attempt: the connection works again and only the rest is sent
    server.state.lock().unwrap().fail_after = None;
    let second = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &server.vp("/in"),
        None,
    );
    assert!(second.failed.is_empty(), "{:?}", second.failed);
    assert_eq!(server.get("/in/big.bin").unwrap(), data);
    assert_eq!(server.state.lock().unwrap().resumed_from, [0, 1_000_000]);
    assert!(server.state.lock().unwrap().parts.is_empty());
}

#[test]
fn cancelled_upload_keeps_the_partial_file_and_continues_later() {
    let tmp = local_dir();
    let data = payload(4_000_000);
    let file = tmp.path().join("c.bin");
    std::fs::write(&file, &data).unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    let holder: Arc<Mutex<Option<JobHandle>>> = Arc::new(Mutex::new(None));
    struct Late(Arc<Mutex<Option<JobHandle>>>, std::sync::atomic::AtomicU32);
    impl ops::ProgressSink for Late {
        fn event(&self, event: ops::ProgressEvent) {
            if matches!(event, ops::ProgressEvent::BytesCopied { .. })
                && self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 1
            {
                if let Some(job) = self.0.lock().unwrap().as_ref() {
                    job.cancel();
                }
            }
        }
    }
    let job = JobHandle::new(Arc::new(Late(holder.clone(), Default::default())));
    *holder.lock().unwrap() = Some(job.clone());
    let report = ops::copy(
        &crate::vfs::LocalVfs,
        &[lp(&file)],
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
        &job,
    );
    assert!(report.cancelled);
    assert!(!server.has("/c.bin"));
    let kept = server
        .state
        .lock()
        .unwrap()
        .parts
        .values()
        .next()
        .unwrap()
        .1
        .len();
    assert!(kept > 0 && kept < data.len(), "partial data kept: {kept}");
    let report = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(server.get("/c.bin").unwrap(), data);
    assert_eq!(server.state.lock().unwrap().resumed_from[1], kept as u64);
}

#[test]
fn changed_source_starts_over_instead_of_continuing() {
    let tmp = local_dir();
    let file = tmp.path().join("v.bin");
    std::fs::write(&file, payload(2_200_000)).unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.state.lock().unwrap().fail_after = Some(1_100_000);
    let first = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
    );
    assert_eq!(first.failed.len(), 1);
    // the source changes (other size): a new identity
    let changed: Vec<u8> = payload(2_300_000)
        .iter()
        .map(|b| b.wrapping_add(1))
        .collect();
    std::fs::write(&file, &changed).unwrap();
    server.state.lock().unwrap().fail_after = None;
    let second = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
    );
    assert!(second.failed.is_empty(), "{:?}", second.failed);
    assert_eq!(server.get("/v.bin").unwrap(), changed);
    assert_eq!(server.state.lock().unwrap().resumed_from, [0, 0]);
}

#[test]
fn existing_target_is_never_replaced_without_a_decision() {
    let tmp = local_dir();
    let file = tmp.path().join("e.txt");
    std::fs::write(&file, b"new").unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.put("/e.txt", b"precious", 5);
    let root = VPath::ftp("s", "/").unwrap();
    // no resolver: skipped
    let report = copy_one(&crate::vfs::LocalVfs, &lp(&file), &*server, &root, None);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(server.get("/e.txt").unwrap(), b"precious");
    // keep both: a new name on the server, original untouched
    let report = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &root,
        Some(&Choose(Resolution::KeepBoth)),
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(server.get("/e.txt").unwrap(), b"precious");
    assert_eq!(server.get("/e (2).txt").unwrap(), b"new");
    // overwrite only on explicit decision
    let report = copy_one(
        &crate::vfs::LocalVfs,
        &lp(&file),
        &*server,
        &root,
        Some(&Choose(Resolution::Overwrite)),
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(server.get("/e.txt").unwrap(), b"new");
}

#[test]
fn a_file_that_appears_during_the_upload_wins_over_the_new_copy() {
    // another client creates the target between the check and the final rename: the
    // no-replace commit refuses, the late file survives and nothing is overwritten
    let tmp = local_dir();
    let file = tmp.path().join("race.txt");
    std::fs::write(&file, b"mine").unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.state.lock().unwrap().inject_before_commit =
        Some(("/race.txt".into(), b"theirs".to_vec()));
    let root = VPath::ftp("s", "/").unwrap();
    let report = copy_one(&crate::vfs::LocalVfs, &lp(&file), &*server, &root, None);
    assert_eq!(report.skipped.len(), 1, "{:?}", report.failed);
    assert_eq!(server.get("/race.txt").unwrap(), b"theirs");
}

#[test]
fn source_size_mismatch_is_not_committed() {
    // a server source that delivers fewer bytes than its listing promised
    struct Lying(Arc<MemServer>);
    impl Vfs for Lying {
        fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
            self.0.list(p)
        }
        fn stat(&self, p: &VPath) -> Result<Entry> {
            let mut entry = self.0.stat(p)?;
            if entry.kind == EntryKind::File {
                entry.size += 10;
            }
            Ok(entry)
        }
        fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
            self.0.open_read(p)
        }
        fn create_write(&self, p: &VPath, m: WriteMode) -> Result<Box<dyn WriteFinish>> {
            self.0.create_write(p, m)
        }
        fn mkdir(&self, p: &VPath) -> Result<()> {
            self.0.mkdir(p)
        }
        fn rename(&self, a: &VPath, b: &VPath, m: ReplaceMode) -> Result<()> {
            self.0.rename(a, b, m)
        }
        fn read_link(&self, p: &VPath) -> Result<String> {
            self.0.read_link(p)
        }
        fn create_symlink(&self, t: &str, p: &VPath) -> Result<()> {
            self.0.create_symlink(t, p)
        }
        fn trash(&self, p: &VPath) -> Result<()> {
            self.0.trash(p)
        }
        fn remove_permanent(&self, p: &VPath) -> Result<()> {
            self.0.remove_permanent(p)
        }
        fn capabilities(&self) -> Caps {
            self.0.capabilities()
        }
        fn remote_endpoint(&self) -> Option<(Scheme, &str)> {
            self.0.remote_endpoint()
        }
    }
    let server = MemServer::new(Scheme::Ftp, "s");
    server.put("/f.txt", b"0123456789", 1);
    let lying = Lying(server.clone());
    let tmp = local_dir();
    let report = copy_one(
        &lying,
        &server.vp("/f.txt"),
        &crate::vfs::LocalVfs,
        &lp(tmp.path()),
        None,
    );
    assert_eq!(report.failed.len(), 1);
    assert!(matches!(report.failed[0].1, Error::SizeMismatch(_)));
    assert!(
        !tmp.path().join("f.txt").exists(),
        "nothing visible under the final name"
    );
    // and a move never removes the source in that case
    let moved = ops::move_(
        &lying,
        &[server.vp("/f.txt")],
        &crate::vfs::LocalVfs,
        &lp(tmp.path()),
        None,
        &JobHandle::silent(),
    );
    assert_eq!(moved.failed.len(), 1);
    assert!(server.has("/f.txt"));
}

#[test]
fn written_size_that_differs_after_commit_is_an_error_and_keeps_the_source() {
    let tmp = local_dir();
    let file = tmp.path().join("m.txt");
    std::fs::write(&file, b"abcdef").unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.state.lock().unwrap().truncate_on_commit = true;
    let moved = ops::move_(
        &crate::vfs::LocalVfs,
        &[lp(&file)],
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert_eq!(moved.failed.len(), 1);
    assert!(matches!(moved.failed[0].1, Error::SizeMismatch(_)));
    assert!(file.exists(), "source stays when the check fails");
    assert!(moved.done.is_empty());
}

// ---------------------------------------------------------------------------- move

#[test]
fn move_between_back_ends_copies_checks_and_removes_the_source() {
    let tmp = local_dir();
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(tree.join("sub")).unwrap();
    std::fs::write(tree.join("a.txt"), b"aaa").unwrap();
    std::fs::write(tree.join("sub/b.txt"), b"bbbb").unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    let report = ops::move_(
        &crate::vfs::LocalVfs,
        &[lp(&tree)],
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(server.get("/tree/a.txt").unwrap(), b"aaa");
    assert_eq!(server.get("/tree/sub/b.txt").unwrap(), b"bbbb");
    assert!(!tree.exists(), "source removed after a verified copy");
}

#[test]
fn move_with_a_partial_failure_leaves_the_source_in_place() {
    let tmp = local_dir();
    let tree = tmp.path().join("tree");
    std::fs::create_dir_all(&tree).unwrap();
    std::fs::write(tree.join("a.txt"), payload(10)).unwrap();
    std::fs::write(tree.join("big.bin"), payload(2_000_000)).unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    server.state.lock().unwrap().fail_after = Some(5);
    let report = ops::move_(
        &crate::vfs::LocalVfs,
        &[lp(&tree)],
        &*server,
        &VPath::ftp("s", "/").unwrap(),
        None,
        &JobHandle::silent(),
    );
    assert!(!report.failed.is_empty());
    assert!(
        tree.join("big.bin").exists(),
        "the failed file is still at the source"
    );
    assert!(
        tree.exists(),
        "the folder is not removed after a partial copy"
    );
}

#[test]
fn move_on_one_connection_renames_without_replacing() {
    let server = MemServer::new(Scheme::Ftp, "s");
    server.dir("/a");
    server.dir("/b");
    server.put("/a/f.txt", b"one", 1);
    server.put("/b/f.txt", b"two", 1);
    server.put("/a/g.txt", b"g", 1);
    let report = ops::move_(
        &*server,
        &[server.vp("/a/g.txt")],
        &*server,
        &server.vp("/b"),
        None,
        &JobHandle::silent(),
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(server.get("/b/g.txt").unwrap(), b"g");
    assert!(!server.has("/a/g.txt"));
    // a clash is handed to the conflict rules, nothing is overwritten
    let report = ops::move_(
        &*server,
        &[server.vp("/a/f.txt")],
        &*server,
        &server.vp("/b"),
        None,
        &JobHandle::silent(),
    );
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(server.get("/b/f.txt").unwrap(), b"two");
    assert_eq!(server.get("/a/f.txt").unwrap(), b"one");
}

#[test]
fn copying_a_folder_into_itself_on_one_connection_is_refused() {
    let server = MemServer::new(Scheme::Ftp, "s");
    server.dir("/a");
    server.dir("/a/sub");
    let report = copy_one(
        &*server,
        &server.vp("/a"),
        &*server,
        &server.vp("/a/sub"),
        None,
    );
    assert!(matches!(report.failed[0].1, Error::DestinationInsideSource));
    let report = copy_one(&*server, &server.vp("/a"), &*server, &server.vp("/"), None);
    assert!(matches!(report.failed[0].1, Error::SameFile));
}

// ---------------------------------------------------------------------------- delete plans

#[test]
fn a_delete_plan_only_runs_on_the_connection_it_was_made_for() {
    let one = MemServer::new(Scheme::Ftp, "one");
    let two = MemServer::new(Scheme::Ftp, "two");
    for server in [&one, &two] {
        server.dir("/d");
        server.put("/d/f.txt", b"x", 1);
    }
    let plan = ops::plan_delete(&*one, &[one.vp("/d")]);
    assert!(!plan.incomplete);
    assert_eq!(plan.files, 1);
    // another connection with identical paths: refused, nothing deleted anywhere
    let report = ops::delete_permanent(&*two, &plan, plan.token, &JobHandle::silent());
    assert_eq!(report.failed.len(), 1);
    assert!(report.done.is_empty());
    assert!(two.has("/d/f.txt") && one.has("/d/f.txt"));
    // the local file system refuses it as well
    let report = ops::delete_permanent(
        &crate::vfs::LocalVfs,
        &plan,
        plan.token,
        &JobHandle::silent(),
    );
    assert!(report.done.is_empty() && !report.failed.is_empty());
    // a local plan is no good for a server either
    let tmp = local_dir();
    std::fs::write(tmp.path().join("x"), b"x").unwrap();
    let local_plan = ops::plan_delete(&crate::vfs::LocalVfs, &[lp(&tmp.path().join("x"))]);
    let report = ops::delete_permanent(&*one, &local_plan, local_plan.token, &JobHandle::silent());
    assert!(report.done.is_empty() && !report.failed.is_empty());
    assert!(tmp.path().join("x").exists());
    // wrong token still fails
    let report = ops::delete_permanent(&*one, &plan, plan.token ^ 1, &JobHandle::silent());
    assert!(report.done.is_empty());
    // on its own connection it works
    let report = ops::delete_permanent(&*one, &plan, plan.token, &JobHandle::silent());
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!one.has("/d") && two.has("/d/f.txt"));
}

#[test]
fn a_plan_with_items_of_another_connection_is_incomplete() {
    let one = MemServer::new(Scheme::Ftp, "one");
    let two = MemServer::new(Scheme::Ftp, "two");
    one.put("/f", b"x", 1);
    two.put("/f", b"x", 1);
    let plan = ops::plan_delete(&*one, &[two.vp("/f")]);
    assert!(plan.incomplete);
    let report = ops::delete_permanent(&*one, &plan, plan.token, &JobHandle::silent());
    assert!(report.done.is_empty());
    assert!(one.has("/f") && two.has("/f"));
}

#[test]
fn server_delete_plan_never_touches_a_local_file_with_the_same_path() {
    // the server path /<tmp>/x equals a real local path: the plan must use the server entry
    let tmp = local_dir();
    let local_file = tmp.path().join("same.txt");
    std::fs::write(&local_file, b"local").unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    let server_path = local_file.to_string_lossy().into_owned();
    server.put(&server_path, b"remote", 1);
    let plan = ops::plan_delete(&*server, &[server.vp(&server_path)]);
    assert!(!plan.incomplete);
    let report = ops::delete_permanent(&*server, &plan, plan.token, &JobHandle::silent());
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert!(!server.has(&server_path));
    assert_eq!(std::fs::read(&local_file).unwrap(), b"local");
}

#[test]
fn server_entry_changed_after_the_plan_is_not_deleted() {
    let server = MemServer::new(Scheme::Ftp, "s");
    server.put("/f.txt", b"abc", 1);
    let plan = ops::plan_delete(&*server, &[server.vp("/f.txt")]);
    server.put("/f.txt", b"abcdef", 2);
    let report = ops::delete_permanent(&*server, &plan, plan.token, &JobHandle::silent());
    assert_eq!(report.failed.len(), 1);
    assert!(matches!(report.failed[0].1, Error::ChangedSincePlan(_)));
    assert!(server.has("/f.txt"));
}

#[test]
fn trash_on_a_server_is_unsupported_and_never_deletes() {
    let server = MemServer::new(Scheme::Ftp, "s");
    server.put("/f.txt", b"abc", 1);
    let report = ops::trash_items(&*server, &[server.vp("/f.txt")], &JobHandle::silent());
    assert_eq!(report.failed.len(), 1);
    assert!(matches!(report.failed[0].1, Error::Unsupported(_)));
    assert!(server.has("/f.txt"));
    assert!(ops::restore_from_trash(&[server.vp("/f.txt")]).is_err());
}

// ---------------------------------------------------------------------------- rename / mkdir

#[test]
fn rename_and_mkdir_work_on_server_locations() {
    let server = MemServer::new(Scheme::Ftp, "s");
    server.dir("/d");
    server.put("/d/a.txt", b"a", 1);
    let result = ops::rename_entry(&*server, &server.vp("/d/a.txt"), "b.txt").unwrap();
    assert_eq!(result.new, server.vp("/d/b.txt"));
    assert!(server.has("/d/b.txt") && !server.has("/d/a.txt"));
    let made = ops::make_dir(&*server, &server.vp("/d"), "sub").unwrap();
    assert_eq!(made, server.vp("/d/sub"));
    assert!(server.has("/d/sub"));
    assert!(ops::rename_entry(&*server, &server.vp("/d/b.txt"), "../x").is_err());
}

// ---------------------------------------------------------------------------- sync

#[test]
fn sync_onto_a_server_is_refused_with_a_clear_message() {
    use crate::compare::{compare_dirs, plan_sync, CompareOptions, SyncMode, SyncOptions};
    let tmp = local_dir();
    std::fs::write(tmp.path().join("a.txt"), b"a").unwrap();
    let server = MemServer::new(Scheme::Ftp, "s");
    let left = lp(tmp.path());
    let right = server.vp("/");
    let result = compare_dirs(
        &crate::vfs::LocalVfs,
        &left,
        &*server,
        &right,
        &CompareOptions::default(),
        &JobHandle::silent(),
    );
    let err = plan_sync(&result, SyncMode::LeftToRight, &SyncOptions::default()).unwrap_err();
    assert!(
        matches!(err, Error::Unsupported(message) if message == crate::compare::MSG_REMOTE_TARGET),
        "{err:?}"
    );
    assert!(
        server.state.lock().unwrap().nodes.len() == 1,
        "the server is untouched"
    );
}

#[test]
fn schemes_know_whether_they_are_remote() {
    assert!(Scheme::Ftp.is_remote() && Scheme::Sftp.is_remote() && Scheme::Plugin.is_remote());
    assert!(!Scheme::Local.is_remote() && !Scheme::Archive.is_remote());
    assert!(Scheme::Ftp.is_server() && Scheme::Sftp.is_server());
    assert!(!Scheme::Plugin.is_server() && !Scheme::Local.is_server());
}

// ---------------------------------------------------------------------------- plugin locations

#[test]
fn plugin_locations_roundtrip_through_the_ipc_format() {
    let cases = [
        (
            VPath::plugin("example", "/a/b c/d.txt").unwrap(),
            "plugin:example!/a/b c/d.txt",
        ),
        (VPath::plugin("x-1", "/").unwrap(), "plugin:x-1!/"),
        (
            VPath::plugin("a1", "/we!rd/100%25").unwrap(),
            "plugin:a1!/we!rd/100%25",
        ),
    ];
    for (path, text) in cases {
        assert_eq!(format_ipc_path(&path), text);
        let parsed = parse_ipc_path(text).unwrap();
        assert_eq!(parsed, path);
        assert_eq!(parsed.scheme(), Scheme::Plugin);
        assert_eq!(parsed.conn_id(), path.conn_id());
        assert!(parsed.scheme().is_remote() && parsed.outer().is_none());
    }
    // a plugin location never equals a server location with the same id and path
    assert_ne!(
        VPath::plugin("a", "/x").unwrap(),
        VPath::ftp("a", "/x").unwrap()
    );
    assert_eq!(
        VPath::plugin("a", "//x///y/").unwrap().path().to_str(),
        Some("/x/y")
    );
}

#[test]
fn forged_plugin_locations_are_rejected() {
    let long_name = format!("plugin:a!/{}", "n".repeat(256));
    let deep = format!("plugin:a!{}", "/d".repeat(129));
    let long_id = format!("plugin:{}!/x", "a".repeat(33));
    let long_path = format!("plugin:a!/{}", vec!["n".repeat(200); 25].join("/"));
    let bad = [
        "plugin:",
        "plugin:abc",
        "plugin:!/x",
        "plugin:ABC!/x",
        "plugin:a_b!/x",
        "plugin:a b!/x",
        "plugin:ab%21!/x",
        "plugin:a\0b!/x",
        "plugin:a!x",
        "plugin:a!",
        "plugin:a!/a/../b",
        "plugin:a!/./b",
        "plugin:a!/a\0b",
        "plugin:a!/a\\b",
        "plugin:a!/a\nb",
        "plugin:a!/a\x1bb",
        &long_name,
        &deep,
        &long_id,
        &long_path,
        // an archive cannot live in a plugin
        "archive:plugin:a!%21/x.zip!/inner",
    ];
    for text in bad {
        assert!(parse_ipc_path(text).is_err(), "must be rejected: {text:?}");
    }
    assert!(VPath::plugin(&"a".repeat(32), "/x").is_ok());
    assert!(VPath::plugin("", "/x").is_err());
    assert!(VPath::archive(VPath::plugin("a", "/x.zip").unwrap(), "/y").is_err());
    let base = VPath::plugin("a", "/").unwrap();
    assert!(base.join("a/b").is_err() && base.join("..").is_err());
    assert_eq!(base.join("ok").unwrap().conn_id(), Some("a"));
    assert_eq!(base.join("ok").unwrap().parent().unwrap(), base);
}

#[test]
fn router_keeps_plugins_apart_from_server_connections() {
    let router = VfsRouter::new();
    let plugin = MemServer::new(Scheme::Plugin, "same");
    let server = MemServer::new(Scheme::Ftp, "same");
    router.register_plugin("same", plugin.clone()).unwrap();
    // the same id as a server connection does not collide
    router.register_remote("same", server.clone()).unwrap();
    let found = router
        .vfs_for(&VPath::plugin("same", "/x").unwrap())
        .unwrap();
    assert_eq!(found.remote_endpoint(), Some((Scheme::Plugin, "same")));
    let found = router.vfs_for(&VPath::ftp("same", "/x").unwrap()).unwrap();
    assert_eq!(found.remote_endpoint(), Some((Scheme::Ftp, "same")));
    assert_eq!(router.plugin_ids(), ["same"]);
    assert!(router.has_plugin("same") && !router.has_plugin("other"));
    // bad ids, a back end of another id or scheme, and duplicates are refused
    assert!(router.register_plugin("SAME", plugin.clone()).is_err());
    assert!(router.register_plugin("other", plugin.clone()).is_err());
    assert!(router
        .register_plugin("srv", MemServer::new(Scheme::Ftp, "srv"))
        .is_err());
    assert!(router
        .register_plugin("same", MemServer::new(Scheme::Plugin, "same"))
        .is_err());
    assert!(router
        .register_remote("plug", MemServer::new(Scheme::Plugin, "plug"))
        .is_err());
    assert!(router
        .register_plugin("loc", Arc::new(crate::vfs::LocalVfs))
        .is_err());
    // an unknown or removed plugin is disconnected and never another back end
    assert!(matches!(
        router.vfs_for(&VPath::plugin("nope", "/x").unwrap()),
        Err(Error::Disconnected)
    ));
    assert!(router.unregister_plugin("same").is_some());
    assert!(router.unregister_plugin("same").is_none());
    assert!(matches!(
        router.vfs_for(&VPath::plugin("same", "/x").unwrap()),
        Err(Error::Disconnected)
    ));
    assert!(router.vfs_for(&VPath::ftp("same", "/x").unwrap()).is_ok());
    assert!(matches!(
        crate::open_path(&VPath::plugin("never-registered", "/").unwrap()),
        Err(Error::Disconnected)
    ));
}

#[test]
fn plugin_sources_copy_to_local_but_never_trash_or_sync_or_pack_into_a_plugin() {
    use crate::compare::{compare_dirs, plan_sync, CompareOptions, SyncMode, SyncOptions};
    let plugin = MemServer::new(Scheme::Plugin, "p");
    plugin.put("/a.txt", b"abc", 1);
    // copy out of the plugin into a local folder works as for a server
    let tmp = local_dir();
    let report = copy_one(
        &*plugin,
        &plugin.vp("/a.txt"),
        &crate::vfs::LocalVfs,
        &lp(tmp.path()),
        None,
    );
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(std::fs::read(tmp.path().join("a.txt")).unwrap(), b"abc");
    // trash is unsupported and nothing is deleted
    let report = ops::trash_items(&*plugin, &[plugin.vp("/a.txt")], &JobHandle::silent());
    assert!(matches!(report.failed[0].1, Error::Unsupported(_)));
    assert!(plugin.has("/a.txt"));
    assert!(ops::restore_from_trash(&[plugin.vp("/a.txt")]).is_err());
    // a plugin folder is no synchronisation target (either side)
    let result = compare_dirs(
        &crate::vfs::LocalVfs,
        &lp(tmp.path()),
        &*plugin,
        &plugin.vp("/"),
        &CompareOptions::default(),
        &JobHandle::silent(),
    );
    let err = plan_sync(&result, SyncMode::LeftToRight, &SyncOptions::default()).unwrap_err();
    assert!(matches!(err, Error::Unsupported(_)), "{err:?}");
    // packing into a plugin location is refused
    let report = crate::archive::pack(
        &crate::vfs::LocalVfs,
        &[lp(tmp.path())],
        &plugin.vp("/x.zip"),
        crate::archive::Format::Zip,
        &JobHandle::silent(),
    );
    assert!(!report.failed.is_empty(), "packing into a plugin must fail");
    assert!(!plugin.has("/x.zip"));
}

#[test]
fn verified_resume_hashes_existing_prefix_and_detects_corruption() {
    for corrupt in [false, true] {
        let tmp = local_dir();
        let data = payload(2_500_000);
        let file = tmp.path().join("big.bin");
        std::fs::write(&file, &data).unwrap();
        let server = MemServer::new(Scheme::Sftp, "verify");
        server.dir("/in");
        server.state.lock().unwrap().fail_after = Some(1_000_000);
        let first = ops::copy_verified(
            &crate::vfs::LocalVfs,
            &[lp(&file)],
            &*server,
            &server.vp("/in"),
            None,
            &JobHandle::silent(),
            ops::VerifyMode::Sha256,
        );
        assert_eq!(first.failed.len(), 1);
        {
            let mut state = server.state.lock().unwrap();
            state.fail_after = None;
            if corrupt {
                state.parts.values_mut().next().unwrap().1[0] ^= 1;
            }
        }
        let second = ops::move_verified(
            &crate::vfs::LocalVfs,
            &[lp(&file)],
            &*server,
            &server.vp("/in"),
            None,
            &JobHandle::silent(),
            ops::VerifyMode::Sha256,
        );
        assert_eq!(server.state.lock().unwrap().resumed_from, [0, 1_000_000]);
        assert!(server.has("/in/big.bin"));
        if corrupt {
            assert!(matches!(second.failed[0].1, Error::VerifyFailed));
            assert_eq!(std::fs::read(file).unwrap(), data);
        } else {
            assert!(second.failed.is_empty(), "{:?}", second.failed);
            assert!(!file.exists());
            assert_eq!(server.get("/in/big.bin").unwrap(), data);
        }
    }
}

#[test]
fn moving_checks_a_resumed_upload_even_without_a_verify_mode() {
    let tmp = local_dir();
    let data = payload(2_500_000);
    let file = tmp.path().join("big.bin");
    std::fs::write(&file, &data).unwrap();
    let server = MemServer::new(Scheme::Sftp, "resume");
    server.dir("/in");
    server.state.lock().unwrap().fail_after = Some(1_000_000);
    let local = crate::vfs::LocalVfs;
    let job = JobHandle::silent();
    let sources = [lp(&file)];
    let run = || ops::move_(&local, &sources, &*server, &server.vp("/in"), None, &job);
    assert_eq!(run().failed.len(), 1);
    {
        let mut state = server.state.lock().unwrap();
        state.fail_after = None;
        state.parts.values_mut().next().unwrap().1[0] ^= 1;
    }
    let report = run();
    assert!(file.exists(), "the damaged upload must not cost the source");
    assert!(matches!(report.failed[0].1, Error::VerifyFailed));
}

#[test]
fn a_link_target_that_is_no_text_stays_local() {
    use std::os::unix::ffi::OsStrExt;
    let tmp = local_dir();
    let link = tmp.path().join("link");
    let raw = std::ffi::OsStr::from_bytes(b"ziel-\xff");
    std::os::unix::fs::symlink(raw, &link).unwrap();
    let server = MemServer::new(Scheme::Sftp, "s");
    let report = ops::move_(
        &crate::vfs::LocalVfs,
        &[lp(&link)],
        &*server,
        &server.vp("/"),
        None,
        &JobHandle::silent(),
    );
    assert!(matches!(
        report.failed[0].1,
        Error::LinkTargetUnsupported(_)
    ));
    assert_eq!(std::fs::read_link(&link).unwrap(), raw);
    assert!(!server.has("/link"));
}

// ------------------------------------------------- the same folder reached in two ways (#154)

type Meddle = Box<dyn Fn(&std::path::Path) + Send + Sync>;

/// A fake server whose files lie in a local folder, as with a share that is opened as a
/// connection and mounted locally as well. `in_place` writes a replaced file where it lies
/// (as FTP does); otherwise a finished upload takes its place.
struct DirServer {
    scheme: Scheme,
    id: String,
    root: std::path::PathBuf,
    in_place: bool,
    /// Answers from an old listing: a name that was just created is not there yet.
    stale: bool,
    /// Which look at a file (counted from 0) reports it one byte longer than it is, as an
    /// outdated cache may.
    wrong_size: Option<usize>,
    looks: std::sync::atomic::AtomicUsize,
    /// Runs with the real path when a helper file is looked for: "another program" acts.
    on_probe: Option<Meddle>,
    /// Shows helper files only if they were created over this connection.
    own_only: bool,
    own: Mutex<Vec<std::path::PathBuf>>,
    /// Runs with the real path after a helper file was opened for reading.
    after_read: Option<Meddle>,
    /// Paths asked for past every cache.
    asked: Mutex<Vec<String>>,
    /// `stat` keeps answering with its first look at a path, as a cached listing does.
    caching: bool,
    cache: Mutex<HashMap<String, Entry>>,
}

impl DirServer {
    fn new(scheme: Scheme, id: &str, root: &std::path::Path, in_place: bool) -> Self {
        Self {
            scheme,
            id: id.into(),
            root: root.into(),
            in_place,
            stale: false,
            wrong_size: None,
            looks: 0.into(),
            on_probe: None,
            own_only: false,
            own: Mutex::default(),
            after_read: None,
            asked: Mutex::default(),
            caching: false,
            cache: Mutex::default(),
        }
    }
    fn vp(&self, path: &str) -> VPath {
        match self.scheme {
            Scheme::Sftp => VPath::sftp(&self.id, path).unwrap(),
            Scheme::Smb => VPath::smb(&self.id, path).unwrap(),
            Scheme::Webdav => VPath::webdav(&self.id, path).unwrap(),
            _ => VPath::ftp(&self.id, path).unwrap(),
        }
    }
    fn real(&self, p: &VPath) -> std::path::PathBuf {
        self.root.join(p.path().strip_prefix("/").unwrap())
    }
    fn look(&self, p: &VPath) -> Result<Entry> {
        if p.path().to_string_lossy().contains("dualfile-probe-") {
            if let Some(act) = &self.on_probe {
                act(&self.real(p));
            }
            let foreign = self.own_only && !self.own.lock().unwrap().contains(&self.real(p));
            if self.stale || foreign {
                return Err(Error::NotFound(p.path().into()));
            }
        }
        let meta = std::fs::symlink_metadata(self.real(p)).map_err(|e| Self::fail(p, e))?;
        let mut entry = Self::entry(p.path().file_name().unwrap_or_default(), &meta);
        if entry.kind == EntryKind::File {
            let look = self
                .looks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            entry.size += u64::from(self.wrong_size == Some(look));
        }
        Ok(entry)
    }
    fn fail(p: &VPath, error: std::io::Error) -> Error {
        crate::error::from_io("Server", p.path(), error)
    }
    fn entry(name: &std::ffi::OsStr, meta: &std::fs::Metadata) -> Entry {
        Entry {
            uid: None,
            gid: None,
            name: name.to_string_lossy().into_owned(),
            kind: if meta.is_dir() {
                EntryKind::Dir
            } else {
                EntryKind::File
            },
            size: meta.len(),
            modified: meta.modified().ok(),
            mode: None,
            hidden: false,
            link_target: None,
            broken_link: false,
            target_kind: None,
            error: None,
        }
    }
}

struct DirWrite {
    file: std::fs::File,
    written: std::path::PathBuf,
    target: std::path::PathBuf,
    shown: VPath,
    mode: WriteMode,
    modified: Option<SystemTime>,
}

impl Write for DirWrite {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.file.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

impl WriteFinish for DirWrite {
    fn commit(&mut self) -> Result<()> {
        if let Some(time) = self.modified {
            self.file.set_modified(time).unwrap();
        }
        if self.written == self.target {
            return Ok(());
        }
        if self.mode == WriteMode::NoReplace && self.target.exists() {
            std::fs::remove_file(&self.written).unwrap();
            return Err(Error::Exists(self.shown.path().into()));
        }
        std::fs::rename(&self.written, &self.target).map_err(|e| DirServer::fail(&self.shown, e))
    }
    fn set_modified(&mut self, modified: SystemTime) -> Result<()> {
        self.modified = Some(modified);
        Ok(())
    }
}

impl Vfs for DirServer {
    fn list(&self, p: &VPath) -> Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for item in std::fs::read_dir(self.real(p)).map_err(|e| Self::fail(p, e))? {
            let item = item.map_err(|e| Self::fail(p, e))?;
            let meta = item.metadata().map_err(|e| Self::fail(p, e))?;
            entries.push(Self::entry(&item.file_name(), &meta));
        }
        Ok(entries)
    }
    fn stat(&self, p: &VPath) -> Result<Entry> {
        if !self.caching {
            return self.look(p);
        }
        let key = p.path().to_string_lossy().into_owned();
        if let Some(entry) = self.cache.lock().unwrap().get(&key) {
            return Ok(entry.clone());
        }
        let entry = self.look(p)?;
        self.cache.lock().unwrap().insert(key, entry.clone());
        Ok(entry)
    }
    fn stat_fresh(&self, p: &VPath) -> Result<Entry> {
        let path = p.path().to_string_lossy().into_owned();
        self.asked.lock().unwrap().push(path);
        self.look(p)
    }
    fn open_read(&self, p: &VPath) -> Result<Box<dyn Read + Send>> {
        let helper = p.path().to_string_lossy().contains("dualfile-probe-");
        if let Some(act) = self.after_read.as_ref().filter(|_| helper) {
            let content = std::fs::read(self.real(p)).map_err(|e| Self::fail(p, e))?;
            act(&self.real(p));
            return Ok(Box::new(Cursor::new(content)));
        }
        let file = std::fs::File::open(self.real(p)).map_err(|e| Self::fail(p, e))?;
        Ok(Box::new(file))
    }
    /// As on WebDAV: a tag that changes with the file, and a removal bound to it.
    fn revision(&self, p: &VPath) -> Result<Option<String>> {
        if self.scheme != Scheme::Webdav {
            return Ok(None);
        }
        use std::os::unix::fs::MetadataExt;
        let meta = std::fs::metadata(self.real(p)).map_err(|e| Self::fail(p, e))?;
        Ok(Some(format!("{}-{}", meta.ino(), meta.len())))
    }
    fn remove_unchanged(&self, p: &VPath, revision: &str) -> Result<()> {
        if self.revision(p)?.as_deref() != Some(revision) {
            return Err(Error::SourceRetained(p.path().into()));
        }
        std::fs::remove_file(self.real(p)).map_err(|e| Self::fail(p, e))
    }
    fn create_write(&self, p: &VPath, mode: WriteMode) -> Result<Box<dyn WriteFinish>> {
        self.own.lock().unwrap().push(self.real(p));
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let target = self.real(p);
        let written = if self.in_place && mode == WriteMode::Replace {
            target.clone()
        } else {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.root.join(format!(".upload-{n}"))
        };
        Ok(Box::new(DirWrite {
            file: std::fs::File::create(&written).map_err(|e| Self::fail(p, e))?,
            written,
            target,
            shown: p.clone(),
            mode,
            modified: None,
        }))
    }
    fn mkdir(&self, p: &VPath) -> Result<()> {
        std::fs::create_dir(self.real(p)).map_err(|e| Self::fail(p, e))
    }
    fn rename(&self, from: &VPath, to: &VPath, mode: ReplaceMode) -> Result<()> {
        if mode == ReplaceMode::NoReplace && self.real(to).exists() {
            return Err(Error::Exists(to.path().into()));
        }
        std::fs::rename(self.real(from), self.real(to)).map_err(|e| Self::fail(from, e))
    }
    fn read_link(&self, _: &VPath) -> Result<String> {
        Err(Error::Unsupported("Links"))
    }
    fn create_symlink(&self, _: &str, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("Links"))
    }
    fn trash(&self, _: &VPath) -> Result<()> {
        Err(Error::Unsupported("Papierkorb"))
    }
    fn remove_permanent(&self, p: &VPath) -> Result<()> {
        let real = self.real(p);
        match real.is_dir() {
            true => std::fs::remove_dir(real),
            false => std::fs::remove_file(real),
        }
        .map_err(|e| Self::fail(p, e))
    }
    fn capabilities(&self) -> Caps {
        Caps {
            can_trash: false,
            can_rename_in_place: true,
        }
    }
    fn remote_endpoint(&self) -> Option<(Scheme, &str)> {
        Some((self.scheme, &self.id))
    }
}

/// Every name below `dir`, to show that nothing is left behind.
fn names_in(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// One folder with a file, reachable as `/data` on two connections and as a local path.
struct Shared {
    tmp: tempfile::TempDir,
    a: DirServer,
    b: DirServer,
}

impl Shared {
    fn new(scheme: Scheme, in_place: bool) -> Self {
        let tmp = local_dir();
        std::fs::create_dir_all(tmp.path().join("data/sub")).unwrap();
        std::fs::write(tmp.path().join("data/f.txt"), b"the only version").unwrap();
        std::fs::write(tmp.path().join("data/sub/g.txt"), b"also the only one").unwrap();
        Self {
            a: DirServer::new(scheme, "a", tmp.path(), in_place),
            b: DirServer::new(scheme, "b", tmp.path(), in_place),
            tmp,
        }
    }
    fn local(&self, rest: &str) -> std::path::PathBuf {
        self.tmp.path().join(rest)
    }
    /// The data is as it was, the items were refused and no helper file is left.
    fn assert_untouched(&self, report: &ops::OpReport, what: &str) {
        assert_eq!(
            std::fs::read(self.local("data/f.txt")).ok().as_deref(),
            Some(&b"the only version"[..]),
            "{what}: the only version is gone or damaged"
        );
        assert_eq!(
            std::fs::read(self.local("data/sub/g.txt")).ok().as_deref(),
            Some(&b"also the only one"[..]),
            "{what}: the only version below the folder is gone or damaged"
        );
        assert!(!report.failed.is_empty(), "{what}: nothing was refused");
        assert!(
            report
                .failed
                .iter()
                .all(|(_, error)| matches!(error, Error::SameEntry)),
            "{what}: {:?}",
            report.failed
        );
        assert_eq!(names_in(&self.local("data")), ["f.txt", "sub"], "{what}");
        assert_eq!(names_in(&self.local("data/sub")), ["g.txt"], "{what}");
        assert_eq!(names_in(self.tmp.path()), ["data"], "{what}");
    }
}

/// Moves or copies `name` (below the shared folder) into the folder it already lies in, in
/// each direction: server to local, local to server, and between two connections.
fn each_direction(scheme: Scheme, in_place: bool, name: &str, moving: bool) {
    let replace = Choose(Resolution::OverwriteAll);
    let job = JobHandle::silent();
    let local = crate::vfs::LocalVfs;
    let run = |sv: &dyn Vfs, src: VPath, dv: &dyn Vfs, dir: VPath| match moving {
        true => ops::move_(sv, &[src], dv, &dir, Some(&replace), &job),
        false => ops::copy(sv, &[src], dv, &dir, Some(&replace), &job),
    };
    let item = format!("/data/{name}");
    let what = format!("{scheme:?} in_place={in_place} moving={moving} {name}");

    let s = Shared::new(scheme, in_place);
    let report = run(&s.a, s.a.vp(&item), &local, lp(&s.local("data")));
    s.assert_untouched(&report, &format!("server to local, {what}"));

    let s = Shared::new(scheme, in_place);
    let source = lp(&s.local(&item[1..]));
    let report = run(&local, source, &s.a, s.a.vp("/data"));
    s.assert_untouched(&report, &format!("local to server, {what}"));

    let s = Shared::new(scheme, in_place);
    let report = run(&s.a, s.a.vp(&item), &s.b, s.b.vp("/data"));
    s.assert_untouched(&report, &format!("server to server, {what}"));
}

#[test]
fn replacing_between_two_views_of_one_folder_keeps_the_only_file() {
    for scheme in [Scheme::Sftp, Scheme::Smb, Scheme::Ftp, Scheme::Webdav] {
        for in_place in [false, true] {
            for moving in [true, false] {
                // The folder is merged into itself, so the file in it meets itself.
                for name in ["f.txt", "sub"] {
                    each_direction(scheme, in_place, name, moving);
                }
            }
        }
    }
}

#[test]
fn replacing_between_different_folders_still_works_and_leaves_no_helper_file() {
    let replace = Choose(Resolution::OverwriteAll);
    let job = JobHandle::silent();
    let local = crate::vfs::LocalVfs;
    for in_place in [false, true] {
        let s = Shared::new(Scheme::Sftp, in_place);
        let other = local_dir();
        std::fs::write(other.path().join("f.txt"), b"old").unwrap();
        std::fs::write(other.path().join("h.txt"), b"new on the server").unwrap();
        std::fs::write(s.local("data/h.txt"), b"old").unwrap();

        // Server to local.
        let target = lp(other.path());
        let report = ops::move_(
            &s.a,
            &[s.a.vp("/data/f.txt")],
            &local,
            &target,
            Some(&replace),
            &job,
        );
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(
            std::fs::read(other.path().join("f.txt")).unwrap(),
            b"the only version"
        );
        assert!(!s.local("data/f.txt").exists());
        // Local to server.
        let source = lp(&other.path().join("h.txt"));
        let report = ops::move_(
            &local,
            &[source],
            &s.a,
            &s.a.vp("/data"),
            Some(&replace),
            &job,
        );
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(
            std::fs::read(s.local("data/h.txt")).unwrap(),
            b"new on the server"
        );
        assert_eq!(names_in(other.path()), ["f.txt"]);
        assert_eq!(names_in(&s.local("data")), ["h.txt", "sub"]);
        assert_eq!(names_in(s.tmp.path()), ["data"]);
    }
}

/// A view that answers from its own cache (FUSE, davfs) does not show the helper file. Then
/// only a different size or content proves two files; the same content keeps the source.
#[test]
fn a_view_that_hides_new_names_never_costs_the_only_file() {
    let replace = Choose(Resolution::OverwriteAll);
    let job = JobHandle::silent();
    let local = crate::vfs::LocalVfs;
    crate::safe_remove::HOOKS.with_borrow_mut(|hooks| hooks.cached_view = true);
    for in_place in [false, true] {
        for moving in [true, false] {
            let run = |sv: &dyn Vfs, src: VPath, dv: &dyn Vfs, dir: VPath| match moving {
                true => ops::move_(sv, &[src], dv, &dir, Some(&replace), &job),
                false => ops::copy(sv, &[src], dv, &dir, Some(&replace), &job),
            };
            let what = format!("in_place={in_place} moving={moving}");
            let intact = |s: &Shared| {
                assert_eq!(
                    std::fs::read(s.local("data/f.txt")).unwrap(),
                    b"the only version",
                    "{what}"
                );
                assert_eq!(names_in(&s.local("data")), ["f.txt", "sub"], "{what}");
            };

            // The same folder, seen through the hiding view as the source.
            let mut s = Shared::new(Scheme::Sftp, in_place);
            s.a.stale = true;
            let report = run(&s.a, s.a.vp("/data/f.txt"), &local, lp(&s.local("data")));
            intact(&s);
            match moving {
                true => assert!(
                    matches!(report.failed[0].1, Error::MaybeSameEntry),
                    "{what}"
                ),
                false => assert!(report.failed.is_empty() && report.done.is_empty(), "{what}"),
            }
            // The other way round the local side looks, and that one sees the helper file.
            let report = run(&local, lp(&s.local("data/f.txt")), &s.a, s.a.vp("/data"));
            intact(&s);
            assert!(matches!(report.failed[0].1, Error::SameEntry), "{what}");

            // Another folder with a file of the same size but other content: replaced.
            let other = local_dir();
            std::fs::write(other.path().join("f.txt"), b"THE OTHER VERSION").unwrap();
            std::fs::write(s.local("data/f.txt"), b"the only version!").unwrap();
            let report = run(&s.a, s.a.vp("/data/f.txt"), &local, lp(other.path()));
            assert!(report.failed.is_empty(), "{what}: {:?}", report.failed);
            assert_eq!(
                std::fs::read(other.path().join("f.txt")).unwrap(),
                b"the only version!",
                "{what}"
            );
            assert_eq!(s.local("data/f.txt").exists(), !moving, "{what}");
            assert_eq!(names_in(other.path()), ["f.txt"], "{what}");

            // Another folder holding the same content already: nothing proves two files.
            std::fs::write(s.local("data/f.txt"), b"the only version!").unwrap();
            let report = run(&s.a, s.a.vp("/data/f.txt"), &local, lp(other.path()));
            assert!(s.local("data/f.txt").exists(), "{what}");
            assert_eq!(report.failed.len(), usize::from(moving), "{what}");
        }
    }
    crate::safe_remove::HOOKS.with_borrow_mut(|hooks| hooks.cached_view = false);
}

// ------------------------------------------------- review of the first fix (0.9.1)

/// An empty folder that meets itself is merged without a single file to refuse. It must
/// stay all the same, also below the moved folder.
#[test]
fn an_empty_folder_reached_in_two_ways_is_not_removed() {
    let job = JobHandle::silent();
    let local = crate::vfs::LocalVfs;
    let replace = Choose(Resolution::OverwriteAll);
    for direction in 0..3 {
        for top in [true, false] {
            let s = Shared::new(Scheme::Sftp, false);
            std::fs::create_dir_all(s.local("data/empty/inner")).unwrap();
            let name = if top { "empty/inner" } else { "empty" };
            let (item, into) = match top {
                true => ("/data/empty/inner", "data/empty"),
                false => ("/data/empty", "data"),
            };
            let server_dir = format!("/{into}");
            let report = match direction {
                0 => ops::move_(
                    &s.a,
                    &[s.a.vp(item)],
                    &local,
                    &lp(&s.local(into)),
                    Some(&replace),
                    &job,
                ),
                1 => ops::move_(
                    &local,
                    &[lp(&s.local(&item[1..]))],
                    &s.a,
                    &s.a.vp(&server_dir),
                    Some(&replace),
                    &job,
                ),
                _ => ops::move_(
                    &s.a,
                    &[s.a.vp(item)],
                    &s.b,
                    &s.b.vp(&server_dir),
                    Some(&replace),
                    &job,
                ),
            };
            let what = format!("direction {direction}, {name}");
            assert!(
                s.local("data/empty/inner").is_dir(),
                "{what}: the folder is gone"
            );
            assert!(
                matches!(report.failed[..], [(_, Error::SameEntry)]),
                "{what}: {:?}",
                report.failed
            );
            assert_eq!(names_in(&s.local("data/empty/inner")), [""; 0], "{what}");
        }
    }
}

/// An FTP server that leaves the helper file out of its answers proves nothing.
#[test]
fn a_server_that_hides_the_helper_file_never_costs_the_only_file() {
    let job = JobHandle::silent();
    let local = crate::vfs::LocalVfs;
    let replace = Choose(Resolution::OverwriteAll);
    let mut s = Shared::new(Scheme::Ftp, false);
    s.a.stale = true;
    std::fs::create_dir(s.local("data/empty")).unwrap();
    let target = lp(&s.local("data"));
    let sources = [
        s.a.vp("/data/f.txt"),
        s.a.vp("/data/sub"),
        s.a.vp("/data/empty"),
    ];
    let report = ops::move_(&s.a, &sources, &local, &target, Some(&replace), &job);
    assert_eq!(
        std::fs::read(s.local("data/f.txt")).unwrap(),
        b"the only version"
    );
    assert_eq!(
        std::fs::read(s.local("data/sub/g.txt")).unwrap(),
        b"also the only one"
    );
    assert!(s.local("data/empty").is_dir());
    assert_eq!(names_in(&s.local("data")), ["empty", "f.txt", "sub"]);
    assert!(report.failed.len() >= 3, "{:?}", report.failed);

    // From another folder an FTP source proves nothing either. Other content is replaced and
    // moved; a merged folder is emptied, but stays.
    let s = Shared::new(Scheme::Ftp, false);
    let other = local_dir();
    std::fs::write(other.path().join("f.txt"), b"an older version").unwrap();
    std::fs::create_dir(other.path().join("sub")).unwrap();
    let sources = [s.a.vp("/data/f.txt"), s.a.vp("/data/sub")];
    let report = ops::move_(
        &s.a,
        &sources,
        &local,
        &lp(other.path()),
        Some(&replace),
        &job,
    );
    assert!(
        matches!(&report.failed[..], [(path, Error::SourceRetained(_))] if *path == s.a.vp("/data/sub")),
        "{:?}",
        report.failed
    );
    assert_eq!(
        std::fs::read(other.path().join("f.txt")).unwrap(),
        b"the only version"
    );
    assert_eq!(
        std::fs::read(other.path().join("sub/g.txt")).unwrap(),
        b"also the only one"
    );
    assert_eq!(names_in(&s.local("data")), ["sub"]);
    assert_eq!(names_in(&s.local("data/sub")), [""; 0]);
    assert_eq!(names_in(other.path()), ["f.txt", "sub"]);
    assert_eq!(names_in(s.tmp.path()), ["data"]);
}

/// What was found for a folder holds for that folder only, not for its path: a link that
/// leads elsewhere by the next file is looked at again.
#[test]
fn a_target_link_bent_onto_the_source_folder_is_noticed() {
    struct BendThenReplace(std::path::PathBuf, std::path::PathBuf);
    impl ConflictResolver for BendThenReplace {
        fn resolve(&self, conflict: &Conflict) -> Resolution {
            if conflict.source_path.path().ends_with("2.txt") {
                std::fs::remove_file(&self.0).unwrap();
                std::os::unix::fs::symlink(&self.1, &self.0).unwrap();
            }
            Resolution::Overwrite
        }
    }
    let tmp = local_dir();
    let (data, other, link) = (
        tmp.path().join("data"),
        tmp.path().join("other"),
        tmp.path().join("link"),
    );
    for dir in [&data, &other] {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("1.txt"), format!("one in {dir:?}")).unwrap();
        std::fs::write(dir.join("2.txt"), format!("two in {dir:?}")).unwrap();
    }
    std::os::unix::fs::symlink(&other, &link).unwrap();
    let server = DirServer::new(Scheme::Sftp, "a", tmp.path(), false);
    let sources = [server.vp("/data/1.txt"), server.vp("/data/2.txt")];
    let bend = BendThenReplace(link.clone(), data.clone());
    let report = ops::move_(
        &server,
        &sources,
        &crate::vfs::LocalVfs,
        &lp(&link),
        Some(&bend),
        &JobHandle::silent(),
    );
    assert_eq!(
        std::fs::read(other.join("1.txt")).unwrap(),
        format!("one in {data:?}").as_bytes()
    );
    assert_eq!(
        std::fs::read(data.join("2.txt")).unwrap(),
        format!("two in {data:?}").as_bytes()
    );
    assert!(
        matches!(report.failed[..], [(_, Error::SameEntry)]),
        "{:?}",
        report.failed
    );
}

/// A file that another program puts under the name of the helper file is not ours to remove.
#[test]
fn a_foreign_file_under_the_name_of_the_helper_file_stays() {
    let job = JobHandle::silent();
    let replace = Choose(Resolution::OverwriteAll);
    for local_target in [true, false] {
        let tmp = local_dir();
        let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
        for dir in [&from, &to] {
            std::fs::create_dir(dir).unwrap();
            std::fs::write(dir.join("f.txt"), format!("{dir:?}")).unwrap();
        }
        let mut source = DirServer::new(Scheme::Sftp, "a", tmp.path(), false);
        let seen = to.clone();
        // The helper file lies in `to`; it is looked for under the same name in `from`.
        source.on_probe = Some(Box::new(move |looked_for| {
            let helper = seen.join(looked_for.file_name().unwrap());
            std::fs::remove_file(&helper).unwrap();
            std::fs::write(&helper, b"somebody else's file").unwrap();
        }));
        let target = DirServer::new(Scheme::Sftp, "b", tmp.path(), false);
        let sources = [source.vp("/from/f.txt")];
        let report = match local_target {
            true => ops::move_(
                &source,
                &sources,
                &crate::vfs::LocalVfs,
                &lp(&to),
                Some(&replace),
                &job,
            ),
            false => ops::move_(
                &source,
                &sources,
                &target,
                &target.vp("/to"),
                Some(&replace),
                &job,
            ),
        };
        let names = names_in(&to);
        let foreign = names.iter().find(|name| name.contains("dualfile-probe-"));
        let foreign =
            foreign.unwrap_or_else(|| panic!("local={local_target}: the foreign file was removed"));
        assert_eq!(
            std::fs::read(to.join(foreign)).unwrap(),
            b"somebody else's file"
        );
        // Nothing is certain then: nothing is replaced, nothing deleted.
        assert_eq!(report.failed.len(), 1, "local={local_target}");
        assert_eq!(
            std::fs::read(to.join("f.txt")).unwrap(),
            format!("{to:?}").as_bytes()
        );
        assert!(from.join("f.txt").exists());
    }
}

/// Behind a cache also the size may be old. Only the content proves two files.
#[test]
fn an_outdated_size_does_not_prove_two_files() {
    crate::safe_remove::HOOKS.with_borrow_mut(|hooks| hooks.cached_view = true);
    let mut s = Shared::new(Scheme::Sftp, false);
    s.a.stale = true;
    // The fourth look is the one the conflict is decided on; the copy saw the true size.
    s.a.wrong_size = Some(3);
    let report = ops::move_(
        &s.a,
        &[s.a.vp("/data/f.txt")],
        &crate::vfs::LocalVfs,
        &lp(&s.local("data")),
        Some(&Choose(Resolution::OverwriteAll)),
        &JobHandle::silent(),
    );
    crate::safe_remove::HOOKS.with_borrow_mut(|hooks| hooks.cached_view = false);
    assert_eq!(
        std::fs::read(s.local("data/f.txt")).ok().as_deref(),
        Some(&b"the only version"[..])
    );
    assert!(
        matches!(report.failed[..], [(_, Error::MaybeSameEntry)]),
        "{:?}",
        report.failed
    );
}

// ------------------------------------------------- second review (0.9.1)

/// A server shows no identity of a folder. So what was found for a path on it is not kept:
/// a link on the server may lead to the target folder by the next file.
#[test]
fn a_source_link_on_the_server_bent_onto_the_target_folder_is_noticed() {
    struct BendThenReplace(std::path::PathBuf, std::path::PathBuf);
    impl ConflictResolver for BendThenReplace {
        fn resolve(&self, conflict: &Conflict) -> Resolution {
            if conflict.source_path.path().ends_with("2.txt") {
                std::fs::remove_file(&self.0).unwrap();
                std::os::unix::fs::symlink(&self.1, &self.0).unwrap();
            }
            Resolution::Overwrite
        }
    }
    let tmp = local_dir();
    let (data, target, link) = (
        tmp.path().join("data"),
        tmp.path().join("dest"),
        tmp.path().join("link"),
    );
    for dir in [&data, &target] {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("1.txt"), format!("one in {dir:?}")).unwrap();
        std::fs::write(dir.join("2.txt"), format!("two in {dir:?}")).unwrap();
    }
    std::os::unix::fs::symlink(&data, &link).unwrap();
    let server = DirServer::new(Scheme::Sftp, "a", tmp.path(), false);
    let sources = [server.vp("/link/1.txt"), server.vp("/link/2.txt")];
    let bend = BendThenReplace(link, target.clone());
    let local = crate::vfs::LocalVfs;
    let report = ops::move_(
        &server,
        &sources,
        &local,
        &lp(&target),
        Some(&bend),
        &JobHandle::silent(),
    );
    assert_eq!(
        std::fs::read(target.join("2.txt")).ok(),
        Some(format!("two in {target:?}").into_bytes()),
        "the only version is gone"
    );
    assert!(
        matches!(report.failed[..], [(_, Error::SameEntry)]),
        "{:?}",
        report.failed
    );
    assert_eq!(names_in(&target), ["1.txt", "2.txt"]);
}

/// An FTP server may show what was uploaded over the connection and hide all else. Not
/// seeing the helper file proves nothing there, whatever the connection itself shows.
#[test]
fn an_ftp_server_that_shows_only_its_own_uploads_proves_nothing() {
    let mut s = Shared::new(Scheme::Ftp, false);
    s.a.own_only = true;
    std::fs::create_dir(s.local("data/empty")).unwrap();
    let report = ops::move_(
        &s.a,
        &[s.a.vp("/data/empty"), s.a.vp("/data/f.txt")],
        &crate::vfs::LocalVfs,
        &lp(&s.local("data")),
        Some(&Choose(Resolution::OverwriteAll)),
        &JobHandle::silent(),
    );
    assert!(s.local("data/empty").is_dir(), "the folder is gone");
    assert_eq!(
        std::fs::read(s.local("data/f.txt")).unwrap(),
        b"the only version"
    );
    assert_eq!(report.failed.len(), 2, "{:?}", report.failed);
    assert_eq!(names_in(&s.local("data")), ["empty", "f.txt", "sub"]);
}

/// On WebDAV the helper file goes only as the revision that was read. What another program
/// put there after the read stays.
#[test]
fn a_helper_file_replaced_after_it_was_read_stays_on_webdav() {
    let tmp = local_dir();
    let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
    for dir in [&from, &to] {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("f.txt"), format!("{dir:?}")).unwrap();
    }
    let source = DirServer::new(Scheme::Webdav, "a", tmp.path(), false);
    let mut target = DirServer::new(Scheme::Webdav, "b", tmp.path(), false);
    target.after_read = Some(Box::new(|helper| {
        std::fs::remove_file(helper).unwrap();
        std::fs::write(helper, b"somebody else's file").unwrap();
    }));
    let report = ops::copy(
        &source,
        &[source.vp("/from/f.txt")],
        &target,
        &target.vp("/to"),
        Some(&Choose(Resolution::OverwriteAll)),
        &JobHandle::silent(),
    );
    let names = names_in(&to);
    let foreign = names.iter().find(|name| name.contains("dualfile-probe-"));
    let foreign = foreign.expect("the foreign file was removed");
    assert_eq!(
        std::fs::read(to.join(foreign)).unwrap(),
        b"somebody else's file"
    );
    assert_eq!(report.failed.len(), 1);
    assert_eq!(
        std::fs::read(to.join("f.txt")).unwrap(),
        format!("{to:?}").into_bytes()
    );
}

/// A merged folder whose identity stays unknown holds back itself only. What was copied out
/// of it with proof is moved.
#[test]
fn an_unsure_folder_keeps_only_itself() {
    crate::safe_remove::HOOKS.with_borrow_mut(|hooks| hooks.cached_view = true);
    let mut s = Shared::new(Scheme::Sftp, false);
    s.a.stale = true;
    std::fs::create_dir(s.local("data/sub/deep")).unwrap();
    std::fs::write(s.local("data/sub/deep/new.txt"), b"new").unwrap();
    let other = local_dir();
    std::fs::create_dir(other.path().join("sub")).unwrap();
    std::fs::write(other.path().join("sub/g.txt"), b"older").unwrap();
    let report = ops::move_(
        &s.a,
        &[s.a.vp("/data/sub")],
        &crate::vfs::LocalVfs,
        &lp(other.path()),
        Some(&Choose(Resolution::OverwriteAll)),
        &JobHandle::silent(),
    );
    crate::safe_remove::HOOKS.with_borrow_mut(|hooks| hooks.cached_view = false);
    assert_eq!(
        std::fs::read(other.path().join("sub/g.txt")).unwrap(),
        b"also the only one"
    );
    assert_eq!(
        std::fs::read(other.path().join("sub/deep/new.txt")).unwrap(),
        b"new"
    );
    // The files and the new folder below are gone from the source, the merged folder stays.
    assert_eq!(names_in(&s.local("data")), ["f.txt", "sub"]);
    assert_eq!(names_in(&s.local("data/sub")), [""; 0]);
    assert!(
        matches!(&report.failed[..], [(path, Error::SourceRetained(_))] if *path == s.a.vp("/data/sub")),
        "{:?}",
        report.failed
    );
}

/// #158: `/data` is copied or moved into a folder inside itself that is reached in another way.
/// Without a check the folder would find its own copy and nest it until the path is too long.
#[test]
fn a_folder_is_not_nested_into_itself_over_a_second_way() {
    let local = crate::vfs::LocalVfs;
    for scheme in [Scheme::Sftp, Scheme::Ftp, Scheme::Webdav] {
        for (inside, moving) in [("data/sub", true), ("data/sub", false), ("data", true)] {
            for way in ["server to local", "local to server", "server to server"] {
                let what = format!("{way}, {scheme:?}, into {inside}, moving={moving}");
                let s = Shared::new(scheme, false);
                // Sorted behind `sub`: also what comes after the discovery has to stay.
                std::fs::write(s.local("data/z.txt"), b"last").unwrap();
                let on_server = format!("/{inside}");
                let (sv, src, dv, dir): (&dyn Vfs, _, &dyn Vfs, _) = match way {
                    "server to local" => (&s.a, s.a.vp("/data"), &local, lp(&s.local(inside))),
                    "local to server" => (&local, lp(&s.local("data")), &s.a, s.a.vp(&on_server)),
                    _ => (&s.a, s.a.vp("/data"), &s.b, s.b.vp(&on_server)),
                };
                let job = JobHandle::silent();
                let report = match moving {
                    true => ops::move_(sv, &[src], dv, &dir, None, &job),
                    false => ops::copy(sv, &[src], dv, &dir, None, &job),
                };
                assert!(
                    matches!(report.failed[..], [(_, Error::DestinationInsideSource)]),
                    "{what}: {:?}",
                    report.failed
                );
                assert!(report.done.iter().all(|path| path.path() != dir.path()));
                for (name, content) in [
                    ("f.txt", "the only version"),
                    ("sub/g.txt", "also the only one"),
                    ("z.txt", "last"),
                ] {
                    let file = s.local("data").join(name);
                    let kept = std::fs::read_to_string(file).unwrap_or_default();
                    assert_eq!(kept, content, "{what}: {name}");
                }
                // The copy holds what came before the discovery, and no copy of itself.
                let copy = s.local(inside).join("data");
                let mut dirs = vec![copy.clone()];
                while let Some(dir) = dirs.pop() {
                    for name in names_in(&dir) {
                        let path = dir.join(&name);
                        assert!(!name.starts_with("dualfile-probe-"), "{what}: {path:?}");
                        if path.is_dir() {
                            dirs.push(path);
                        } else {
                            let below = path.strip_prefix(&copy).unwrap();
                            assert!(!below.starts_with("sub/data"), "{what}: {path:?}");
                            assert!(!below.starts_with("data"), "{what}: {path:?}");
                        }
                    }
                }
            }
        }
    }
}

/// The check asks once per folder that is named like the copy, and never otherwise.
#[test]
fn folders_of_the_same_name_are_copied_and_cost_one_question_each() {
    for scheme in [Scheme::Sftp, Scheme::Ftp, Scheme::Webdav] {
        let (from, to) = (local_dir(), local_dir());
        std::fs::create_dir_all(from.path().join("foo/foo/foo/foo")).unwrap();
        std::fs::create_dir_all(from.path().join("foo/bar/baz")).unwrap();
        std::fs::write(from.path().join("foo/foo/foo/foo/deep.txt"), b"deep").unwrap();
        std::fs::write(from.path().join("foo/foo/mid.txt"), b"mid").unwrap();
        std::fs::write(from.path().join("foo/bar/baz/b.txt"), b"b").unwrap();
        let server = DirServer::new(scheme, "a", from.path(), false);
        let local = crate::vfs::LocalVfs;
        let job = JobHandle::silent();
        let report = ops::copy(
            &server,
            &[server.vp("/foo")],
            &local,
            &lp(to.path()),
            None,
            &job,
        );
        assert!(report.failed.is_empty(), "{scheme:?}: {:?}", report.failed);
        for name in [
            "foo/foo/foo/foo/deep.txt",
            "foo/foo/mid.txt",
            "foo/bar/baz/b.txt",
        ] {
            assert!(to.path().join(name).exists(), "{scheme:?}: {name}");
        }
        let asked = server.asked.lock().unwrap();
        let questions = asked.iter().filter(|path| !path.contains("probe"));
        assert_eq!(questions.count(), 3, "{scheme:?}: {asked:?}");

        // Nothing is named like the copy: not one question.
        let server = DirServer::new(scheme, "a", from.path(), false);
        let empty = local_dir();
        let target = lp(empty.path());
        let report = ops::copy(
            &server,
            &[server.vp("/foo/bar")],
            &local,
            &target,
            None,
            &job,
        );
        assert!(report.skipped.is_empty() && report.failed.is_empty());
        assert!(empty.path().join("bar/baz/b.txt").exists());
        assert!(server.asked.lock().unwrap().is_empty(), "{scheme:?}");
    }
}

/// Harder views: an FTP server that does not show the helper file, and a copy that was there
/// before. With "retry" as the answer to every error the job still comes to an end.
#[test]
fn a_nested_copy_is_noticed_without_the_helper_file_and_in_an_older_copy() {
    struct Again;
    impl ops::ErrorResolver for Again {
        fn resolve(&self, _: &VPath, _: &Error) -> ops::ErrorDecision {
            ops::ErrorDecision::Retry
        }
    }
    let replace = Choose(Resolution::OverwriteAll);
    let local = crate::vfs::LocalVfs;
    for (hidden, older) in [(true, false), (false, true), (true, true)] {
        let mut s = Shared::new(Scheme::Ftp, false);
        s.a.stale = hidden;
        if older {
            std::fs::create_dir_all(s.local("data/sub/data/sub")).unwrap();
            std::fs::write(s.local("data/sub/data/f.txt"), b"older").unwrap();
        }
        let job = JobHandle::silent().with_error_resolver(Some(Arc::new(Again)));
        let dir = lp(&s.local("data/sub"));
        let report = ops::move_(&s.a, &[s.a.vp("/data")], &local, &dir, Some(&replace), &job);
        let what = format!("hidden={hidden} older={older}");
        assert!(
            report
                .failed
                .iter()
                .any(|(_, error)| matches!(error, Error::DestinationInsideSource)),
            "{what}: {:?}",
            report.failed
        );
        for name in ["data/f.txt", "data/sub/g.txt"] {
            assert!(s.local(name).exists(), "{what}: {name}");
        }
        assert!(!s.local("data/sub/data/sub/data/f.txt").exists(), "{what}");
    }
}

#[test]
fn skipping_a_folder_conflict_cannot_hide_a_nested_move() {
    let s = Shared::new(Scheme::Sftp, false);
    std::fs::create_dir(s.local("data/sub/data")).unwrap();
    std::fs::write(s.local("data/sub/data/sub"), b"existing").unwrap();
    let report = ops::move_(
        &s.a,
        &[s.a.vp("/data")],
        &s.b,
        &s.b.vp("/data/sub"),
        None,
        &JobHandle::silent(),
    );
    assert!(s.local("data/f.txt").exists());
    assert!(matches!(
        report.failed[..],
        [(_, Error::DestinationInsideSource)]
    ));
}

#[test]
fn checked_names_do_not_hide_a_nested_copy() {
    for moving in [true, false] {
        let s = Shared::new(Scheme::Sftp, false);
        let sources = [s.a.vp("/data")];
        let dir = s.b.vp("/data/sub");
        let job = JobHandle::silent();
        let scan = ops::scan_names(
            &s.a,
            &sources,
            crate::names::NameProfile::Compatible,
            ops::NAME_SCAN_LIMITS,
            &job,
        );
        let job = job.with_checked_names(scan);
        let report = if moving {
            ops::move_(&s.a, &sources, &s.b, &dir, None, &job)
        } else {
            ops::copy(&s.a, &sources, &s.b, &dir, None, &job)
        };
        assert!(matches!(
            report.failed[..],
            [(_, Error::DestinationInsideSource)]
        ));
        assert!(s.local("data/f.txt").exists());
        assert!(s.local("data/sub/g.txt").exists());
    }
}

fn reviewed(source: &DirServer, target: &DirServer) -> ops::transfer::Plan {
    use crate::exclude::ScanRoot;
    let roots = ["/from", "/to"].map(|dir| ScanRoot::local(std::path::Path::new(dir)));
    ops::transfer::Plan::new(
        source,
        target,
        &[source.vp("/from/f.txt")],
        target.vp("/to"),
        false,
        ops::VerifyMode::Off,
        crate::names::NameProfile::Standard,
        (&Default::default(), roots),
    )
}

fn from_and_to(tmp: &tempfile::TempDir) -> std::path::PathBuf {
    for (dir, content) in [("from", "new"), ("to", "old")] {
        std::fs::create_dir(tmp.path().join(dir)).unwrap();
        std::fs::write(tmp.path().join(dir).join("f.txt"), content).unwrap();
    }
    tmp.path().join("to/f.txt")
}

/// A listing the server connection still has in its cache must not vouch for the file that
/// a reviewed replace takes away.
#[test]
fn a_reviewed_replace_asks_past_the_cache() {
    let tmp = local_dir();
    let there = from_and_to(&tmp);
    let source = DirServer::new(Scheme::Ftp, "a", tmp.path(), false);
    let mut target = DirServer::new(Scheme::Ftp, "b", tmp.path(), false);
    target.caching = true;
    let mut plan = reviewed(&source, &target);
    assert!(plan.overwrite(&[0]) && plan.select(&[0]));
    std::fs::write(&there, "from another client").unwrap();
    let report = plan.run(&source, &target, &Default::default(), &JobHandle::silent());
    assert_eq!(report.warnings[0].1, "targetChanged");
    assert_eq!(std::fs::read(&there).unwrap(), b"from another client");
}

/// WebDAV shows no time: a file of the same size is told apart by its revision only.
#[test]
fn a_reviewed_replace_keeps_another_revision_on_webdav() {
    let tmp = local_dir();
    let there = from_and_to(&tmp);
    let source = DirServer::new(Scheme::Webdav, "a", tmp.path(), false);
    let target = DirServer::new(Scheme::Webdav, "b", tmp.path(), false);
    let mut plan = reviewed(&source, &target);
    assert!(plan.overwrite(&[0]) && plan.select(&[0]));
    // Same size and time, another file. The old one keeps its inode, so the new one differs.
    let time = std::fs::metadata(&there).unwrap().modified().unwrap();
    std::fs::rename(&there, tmp.path().join("kept")).unwrap();
    std::fs::write(&there, "NEW").unwrap();
    let file = std::fs::File::options().write(true).open(&there).unwrap();
    file.set_modified(time).unwrap();
    let report = plan.run(&source, &target, &Default::default(), &JobHandle::silent());
    assert_eq!(report.warnings[0].1, "targetChanged");
    assert_eq!(std::fs::read(&there).unwrap(), b"NEW");
}
