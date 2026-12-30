use super::super::{lock, AppState, EventSink};
use crate::connections::{
    AuthDto, ConnectOutcomeDto, ConnectionProfileDto, RemoteParts, SecretStoreDto, TrustDecisionDto,
};
use crate::convert::{CoreEventDto, DeletePlanInput, UiError};
use dualfile_core::connections::{ConnectionProtocol, ConnectionTls, SshTransport};
use dualfile_core::jobs::JobState;
use dualfile_core::settings::{self, LoadOutcome};
use dualfile_remote::fake::{FakeConnector, FakeServer};
use dualfile_remote::secret::Secret;
use dualfile_remote::secret_store::{FakeKeychain, SecretVault};
use dualfile_remote::sftp_fake::{FakeSftpConnector, FakeSftpServer, HostKey};
use dualfile_remote::trust::{CertObservation, ChainStatus, PinStore};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;

const PW: &str = "marker-PW-4711";

struct ChannelSink(Mutex<Sender<CoreEventDto>>);
impl EventSink for ChannelSink {
    fn emit(&self, event: CoreEventDto) {
        let _ = self.0.lock().unwrap().send(event);
    }
}

struct Fx {
    state: AppState,
    events: Receiver<CoreEventDto>,
    root: tempfile::TempDir,
    ftp: FakeServer,
    sftp: FakeSftpServer,
    keychain: Arc<FakeKeychain>,
}

struct PausingConnector {
    inner: FakeConnector,
    after_connect: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl dualfile_remote::manager::Connector for PausingConnector {
    type Transport = dualfile_remote::fake::FakeTransport;

    fn connect(
        &self,
        params: &dualfile_remote::profile::ConnectParams,
        password: &dualfile_remote::secret::Secret,
        verifier: Arc<dyn dualfile_remote::trust::CertVerifier>,
    ) -> dualfile_remote::error::TResult<Self::Transport> {
        let result =
            dualfile_remote::manager::Connector::connect(&self.inner, params, password, verifier);
        if let Some(hook) = &self.after_connect {
            hook();
        }
        result
    }
}

fn fixture() -> Fx {
    fixture_with_pause(None)
}

fn fixture_with_pause(after_connect: Option<Arc<dyn Fn() + Send + Sync>>) -> Fx {
    fixture_with_hooks(after_connect, None)
}

struct HookKeychain {
    inner: Arc<FakeKeychain>,
    hook: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl dualfile_remote::secret_store::SecretStore for HookKeychain {
    fn get(
        &self,
        key: &str,
    ) -> Result<Option<Secret>, dualfile_remote::secret_store::SecretStoreError> {
        if let Some(hook) = &self.hook {
            hook();
        }
        dualfile_remote::secret_store::SecretStore::get(&self.inner, key)
    }
    fn set(
        &self,
        key: &str,
        secret: &Secret,
    ) -> Result<(), dualfile_remote::secret_store::SecretStoreError> {
        dualfile_remote::secret_store::SecretStore::set(&self.inner, key, secret)
    }
    fn delete(&self, key: &str) -> Result<(), dualfile_remote::secret_store::SecretStoreError> {
        if let Some(hook) = &self.hook {
            hook();
        }
        dualfile_remote::secret_store::SecretStore::delete(&self.inner, key)
    }
}

fn fixture_with_hooks(
    after_connect: Option<Arc<dyn Fn() + Send + Sync>>,
    keychain_hook: Option<Arc<dyn Fn() + Send + Sync>>,
) -> Fx {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(root.path().join("home")).unwrap();
    let ftp = FakeServer::new();
    ftp.state().password = PW.into();
    ftp.state().cert = Some(CertObservation {
        sha256: [7; 32],
        chain: ChainStatus::UnknownIssuer,
        hostname_ok: true,
        key_type: None,
    });
    let sftp = FakeSftpServer::new();
    sftp.state().password = PW.into();
    let keychain = FakeKeychain::new();
    let (tx, events) = channel();
    let state = AppState::with_remote(
        Arc::new(ChannelSink(Mutex::new(tx))),
        root.path().join("home"),
        root.path().join("config"),
        RemoteParts::with_connectors(
            SecretVault::new(Box::new(HookKeychain {
                inner: keychain.clone(),
                hook: keychain_hook,
            })),
            PausingConnector {
                inner: FakeConnector {
                    server: ftp.clone(),
                },
                after_connect,
            },
            FakeSftpConnector {
                server: sftp.clone(),
            },
        ),
    );
    Fx {
        state,
        events,
        root,
        ftp,
        sftp,
        keychain,
    }
}

#[test]
fn reset_revokes_confirmation_waiting_for_the_same_server() {
    let f = fixture();
    let a = f.save(dto("A", ConnectionProtocol::Ftps));
    let b = f.save(dto("B", ConnectionProtocol::Ftps));
    let ConnectOutcomeDto::NeedsTrust { fingerprint, .. } = f
        .state
        .connection_connect(&b, Some(PW.into()), None)
        .unwrap()
    else {
        panic!("expected trust question")
    };
    let key = lock(&f.state.connections.pending)
        .get(&b)
        .unwrap()
        .pin_key
        .clone();
    let pin_lock = lock(&f.state.connections.pin_locks)
        .get(&key)
        .unwrap()
        .clone();
    let held = lock(&pin_lock);
    std::thread::scope(|scope| {
        let attempt = scope.spawn(|| {
            f.state
                .connection_trust(&b, TrustDecisionDto::Always, &fingerprint)
        });
        // Map + this test + the waiting attempt each own one Arc.
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while Arc::strong_count(&pin_lock) < 3 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        let waiting = Arc::strong_count(&pin_lock) == 3;
        let reset = f.state.connection_reset_trust(&a);
        drop(held);
        let result = attempt.join().unwrap();
        assert!(waiting, "attempt never reached the pin lock");
        reset.unwrap();
        assert_eq!(kind(result), "invalidInput");
    });
    assert!(f.state.connections.pins.get(&key).is_none());
    assert!(f.state.profile(&b).unwrap().pins.is_empty());
    assert!(!lock(&f.state.connections.pending).contains_key(&b));
    assert!(f.state.router.remote_ids().is_empty());
}

#[test]
fn profile_keychain_calls_do_not_hold_settings_lock() {
    use std::sync::atomic::{AtomicBool, Ordering};
    for action in ["save", "turn_off", "delete"] {
        let armed = Arc::new(AtomicBool::new(false));
        let hook_armed = armed.clone();
        let (entered_tx, entered_rx) = channel();
        let (release_tx, release_rx) = channel();
        let release_rx = Mutex::new(release_rx);
        let f = fixture_with_hooks(
            None,
            Some(Arc::new(move || {
                if hook_armed.swap(false, Ordering::SeqCst) {
                    entered_tx.send(()).unwrap();
                    release_rx
                        .lock()
                        .unwrap()
                        .recv_timeout(std::time::Duration::from_secs(10))
                        .unwrap();
                }
            })),
        );
        let mut profile = dto("Saved", ConnectionProtocol::Ftps);
        profile.save_secret = true;
        let id = f.save(profile.clone());
        profile.id = id.clone();
        f.state.secret_set(&id, PW.into()).unwrap();
        armed.store(true, Ordering::SeqCst);
        std::thread::scope(|scope| {
            let writer = scope.spawn(|| {
                if action == "delete" {
                    f.state.connection_delete(&id)
                } else {
                    profile.save_secret = action != "turn_off";
                    if action == "turn_off" {
                        profile.name = "Renamed".into();
                    }
                    f.state.connection_save(profile).map(|_| ())
                }
            });
            entered_rx
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            let available = f.state.connections.settings_lock.try_lock().is_ok();
            if available {
                let mut other = dto("OpenSSH", ConnectionProtocol::Sftp);
                other.transport = SshTransport::Openssh;
                if action == "turn_off" {
                    other.name = "RENAMED".into();
                    assert_eq!(kind(f.state.connection_save(other.clone())), "invalidInput");
                    other.name = "OpenSSH".into();
                }
                f.state.connection_save(other).unwrap();
                assert_eq!(kind(f.state.secret_set(&id, PW.into())), "invalidInput");
                assert_eq!(kind(f.state.connection_reset_trust(&id)), "invalidInput");
            }
            release_tx.send(()).unwrap();
            writer.join().unwrap().unwrap();
            assert!(
                available,
                "{action} held settings_lock during keychain access"
            );
        });
    }
}

#[test]
fn settings_and_reset_progress_during_connect_and_stale_result_is_discarded() {
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    let release_rx = Mutex::new(release_rx);
    let f = fixture_with_pause(Some(Arc::new(move || {
        entered_tx.send(()).unwrap();
        release_rx
            .lock()
            .unwrap()
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
    })));
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    let state = &f.state;
    std::thread::scope(|scope| {
        let attempt = scope.spawn(|| {
            state.connect_with(
                &id,
                Some(dualfile_remote::secret::Secret::new(PW)),
                crate::connections::DecisionConfirm::decided(
                    dualfile_remote::trust::TrustDecision::TrustAlways,
                    dualfile_remote::trust::hex(&[7; 32]),
                ),
                None,
                None,
            )
        });
        entered_rx
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        let available = state.connections.settings_lock.try_lock().is_ok();
        if available {
            state
                .save_settings(&state.load_settings().settings)
                .unwrap();
            state.connection_reset_trust(&id).unwrap();
            let other = state.connection_save(dto("Other", ConnectionProtocol::Ftps));
            assert!(other.is_ok());
        }
        release_tx.send(()).unwrap();
        let result = attempt.join().unwrap();
        assert!(available, "network connect held settings_lock");
        assert_eq!(kind(result), "invalidInput");
    });
    assert!(state.router.remote_ids().is_empty());
    assert!(state.profile(&id).unwrap().pins.is_empty());
    assert!(state.connections.active.lock().unwrap().is_empty());
}

#[test]
fn nfs_profile_round_trips_and_connect_takes_the_nfs_path() {
    let f = fixture();
    let mut d = dto("Nas", ConnectionProtocol::Nfs);
    d.port = 2049;
    d.user = String::new();
    d.export = "relative/path".into();
    d.uid = 1234;
    d.gid = 4321;
    let id = f.save(d);
    let p = f.state.profile(&id).unwrap();
    assert_eq!(
        (p.export.as_str(), p.uid, p.gid),
        ("relative/path", 1234, 4321)
    );
    let back = ConnectionProfileDto::from(p.clone());
    assert_eq!((back.uid, back.gid), (1234, 4321));
    assert_eq!(back.into_profile().export, "relative/path");
    // The FTP route would try the network; only NfsProfile::validate rejects this export.
    let err = f.state.connection_connect(&id, None, None).unwrap_err();
    assert_eq!(err.kind, "invalidInput");
}

fn dto(name: &str, protocol: ConnectionProtocol) -> ConnectionProfileDto {
    ConnectionProfileDto {
        transport: SshTransport::Builtin,
        system_url: None,
        share: String::new(),
        domain: String::new(),
        guest: false,
        export: String::new(),
        uid: 1000,
        gid: 1000,
        id: String::new(),
        name: name.into(),
        protocol,
        host: "files.example.org".into(),
        port: if protocol == ConnectionProtocol::Sftp {
            22
        } else {
            21
        },
        user: "user".into(),
        start_folder: None,
        tls: if protocol == ConnectionProtocol::Ftps {
            ConnectionTls::Explicit
        } else {
            ConnectionTls::None
        },
        allow_plaintext: false,
        auth: AuthDto::Password,
        save_secret: false,
    }
}

fn drain_events(f: &Fx) -> Vec<CoreEventDto> {
    f.events.try_iter().collect()
}

#[test]
fn connections_changed_is_emitted_on_success_only() {
    let f = fixture();
    let id = f.save(dto("A", ConnectionProtocol::Ftps));
    assert_eq!(drain_events(&f), vec![CoreEventDto::ConnectionsChanged]);
    // A rejected save changes nothing, so it tells nobody.
    let mut bad = dto("A", ConnectionProtocol::Ftps);
    bad.id = "missing".into();
    assert!(f.state.connection_save(bad).is_err());
    assert!(f.state.connection_delete("missing").is_err());
    assert!(drain_events(&f).is_empty());
    f.state.connection_delete(&id).unwrap();
    assert_eq!(drain_events(&f), vec![CoreEventDto::ConnectionsChanged]);
}

#[test]
fn connect_refuses_a_profile_that_changed_since_the_ui_saw_it() {
    let f = fixture();
    let id = f.save(dto("A", ConnectionProtocol::Ftps));
    let seen = ConnectionProfileDto::from(f.state.profile(&id).unwrap());
    // Same profile: connects (pins are not part of what the UI sees).
    let ok = f
        .state
        .connection_connect(&id, Some(PW.into()), Some(&seen))
        .unwrap();
    assert!(matches!(
        ok,
        ConnectOutcomeDto::Connected { .. } | ConnectOutcomeDto::NeedsTrust { .. }
    ));
    // The editor window changes the target meanwhile.
    let mut edited = seen.clone();
    edited.host = "other.example.org".into();
    f.state.connection_save(edited).unwrap();
    let err = f
        .state
        .connection_connect(&id, Some(PW.into()), Some(&seen))
        .unwrap_err();
    assert_eq!(err.kind, "invalidInput");
    assert_eq!(err.message, "Das Verbindungsprofil wurde geändert");
    // Without the expectation the old call shape still works (no host reached in the fake).
    assert!(f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .is_ok());
}

impl Fx {
    fn save(&self, d: ConnectionProfileDto) -> String {
        self.state.connection_save(d).unwrap().profile.id
    }
    fn settings_text(&self) -> String {
        std::fs::read_to_string(self.root.path().join("config/settings.json")).unwrap_or_default()
    }
    /// FTPS profile, connected (trust given).
    fn connect_ftps(&self) -> (String, String) {
        let id = self.save(dto("FTPS", ConnectionProtocol::Ftps));
        let fingerprint = match self
            .state
            .connection_connect(&id, Some(PW.into()), None)
            .unwrap()
        {
            ConnectOutcomeDto::NeedsTrust { fingerprint, .. } => fingerprint,
            other => panic!("{other:?}"),
        };
        match self
            .state
            .connection_trust(&id, TrustDecisionDto::Always, &fingerprint)
            .unwrap()
        {
            ConnectOutcomeDto::Connected { root, .. } => (id, root),
            other => panic!("{other:?}"),
        }
    }
    fn local(&self, rel: &str) -> String {
        self.root.path().join(rel).to_string_lossy().into_owned()
    }
    fn wait(&self, job: u64) -> JobState {
        self.state.jobs.wait(job).unwrap().state
    }
}

fn kind(result: Result<impl std::fmt::Debug, UiError>) -> String {
    result.unwrap_err().kind
}

#[test]
fn system_profile_dto_roundtrip_disconnect_and_secret_rejection() {
    use crate::connections::ConnectionProfileDto;
    use dualfile_core::system_places::parse_url;
    let f = fixture();
    let profile = parse_url("dav://nas/team", "dolphin", "Team")
        .unwrap()
        .profile();
    let dto = ConnectionProfileDto::from(profile.clone());
    assert_eq!(dto.clone().into_profile(), profile);
    let id = f.save(dto);
    let entry = f
        .state
        .connections_list()
        .into_iter()
        .find(|e| e.profile.id == id)
        .unwrap();
    assert_eq!(entry.profile.system_url.as_deref(), Some("dav://nas/team"));
    assert!(!entry.secret_set);
    assert!(f.state.secret_set(&id, "secret".into()).is_err());
    f.state.connection_disconnect(&id).unwrap();
    assert!(f.keychain.keys().is_empty());
    f.state.connection_delete(&id).unwrap();
}

#[test]
fn reset_trust_closes_the_open_connection() {
    let f = fixture();
    let (id, _) = f.connect_ftps();
    assert!(f.state.connections_list()[0].connected);
    f.state.connection_reset_trust(&id).unwrap();
    assert!(!f.state.connections_list()[0].connected);
    assert!(f.state.router.remote_ids().is_empty());
}

#[test]
fn changing_the_server_drops_the_saved_secret_and_connection_but_renaming_keeps_it() {
    let f = fixture();
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Valid;
    let mut d = dto("FTPS", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d.clone());
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert_eq!(f.keychain.keys(), [format!("dualfile:{id}")]);
    d.id = id.clone();
    // same server, other name: nothing is lost
    d.name = "Renamed".into();
    f.state.connection_save(d.clone()).unwrap();
    assert_eq!(f.keychain.keys(), [format!("dualfile:{id}")]);
    assert!(f.state.connections_list()[0].connected);
    // other host, still "save": the old password is gone and so is the session
    d.host = "other.example.org".into();
    f.state.connection_save(d).unwrap();
    assert!(f.keychain.keys().is_empty());
    assert!(!f.state.connections_list()[0].connected);
}

#[test]
fn listing_loss_updates_status_and_explicit_reconnect_replaces_dead_session() {
    let f = fixture();
    let (id, root) = f.connect_ftps();
    let old = f.state.connections_list()[0].connection_id.clone();
    f.ftp.disconnect_everybody();
    f.ftp.state().refuse_connects_after = Some(0);
    assert!(f.state.list(&root).is_err());
    let entry = &f.state.connections_list()[0];
    assert!(!entry.connected);
    assert_eq!(entry.connection_id, old);
    f.ftp.state().refuse_connects_after = None;
    let outcome = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert!(matches!(outcome, ConnectOutcomeDto::Connected { .. }));
    let entry = &f.state.connections_list()[0];
    assert!(entry.connected);
    assert_ne!(entry.connection_id, old);
}

#[test]
fn old_settings_migrate_and_openssh_keeps_pins_without_secrets() {
    let f = fixture();
    let mut p = dto("SSH", ConnectionProtocol::Sftp);
    let id = f.save(p.clone());
    let mut settings = settings::load(&f.state.config_dir).0;
    settings.connections[0]
        .pins
        .push(dualfile_core::connections::PinEntry {
            protocol: dualfile_core::connections::PinProtocol::Sftp,
            host: p.host.clone(),
            port: p.port,
            sha256: "ab".repeat(32),
            key_type: Some("ssh-ed25519".into()),
        });
    let mut old = serde_json::to_value(&settings).unwrap();
    old["version"] = serde_json::json!(3);
    old["connections"][0]
        .as_object_mut()
        .unwrap()
        .remove("transport");
    std::fs::write(
        f.state.config_dir.join("settings.json"),
        serde_json::to_vec(&old).unwrap(),
    )
    .unwrap();
    let (loaded, outcome) = settings::load(&f.state.config_dir);
    assert_eq!(
        outcome,
        LoadOutcome::Migrated {
            from: 3,
            to: settings::SETTINGS_VERSION
        }
    );
    assert_eq!(loaded.connections[0].transport, SshTransport::Builtin);
    p.id = id.clone();
    p.transport = SshTransport::Openssh;
    p.host = "nas".into();
    p.user.clear();
    p.port = 0;
    f.state.connection_save(p).unwrap();
    assert_eq!(
        settings::load(&f.state.config_dir).0.connections[0].pins,
        loaded.connections[0].pins
    );
    assert!(f.state.secret_set(&id, "must-not-save".into()).is_err());
    assert!(f.state.connection_reset_trust(&id).is_err());
    assert!(!f.settings_text().contains("must-not-save"));
}

#[test]
fn profiles_are_saved_listed_validated_and_deleted() {
    let f = fixture();
    assert!(f.state.connections_list().is_empty());
    let id = f.save(dto("Server", ConnectionProtocol::Ftps));
    let list = f.state.connections_list();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].profile.id, id);
    assert!(!list[0].connected && !list[0].secret_set);
    // a duplicate name (any case) and bad values are refused, nothing is stored
    let mut dup = dto("server", ConnectionProtocol::Ftps);
    assert_eq!(kind(f.state.connection_save(dup.clone())), "invalidInput");
    dup.name = "Anderer".into();
    dup.host = "a b".into();
    assert_eq!(kind(f.state.connection_save(dup)), "invalidInput");
    let mut plain = dto("Klartext", ConnectionProtocol::Ftp);
    plain.tls = ConnectionTls::Explicit;
    assert_eq!(kind(f.state.connection_save(plain)), "invalidInput");
    assert_eq!(f.state.connections_list().len(), 1);
    // change in place
    let mut edit = list[0].profile.clone();
    edit.name = "Umbenannt".into();
    f.state.connection_save(edit).unwrap();
    assert_eq!(f.state.connections_list()[0].profile.name, "Umbenannt");
    // an unknown id is not created by saving
    let mut ghost = dto("Geist", ConnectionProtocol::Ftps);
    ghost.id = "zz9".into();
    assert_eq!(kind(f.state.connection_save(ghost)), "notFound");
    f.state.connection_delete(&id).unwrap();
    assert!(f.state.connections_list().is_empty());
    assert_eq!(kind(f.state.connection_delete(&id)), "notFound");
}

#[test]
fn at_most_the_profile_limit_is_stored() {
    let f = fixture();
    for i in 0..dualfile_core::connections::MAX_CONNECTIONS {
        f.state
            .connection_save(dto(&format!("S{i}"), ConnectionProtocol::Ftps))
            .unwrap();
    }
    assert_eq!(
        kind(
            f.state
                .connection_save(dto("Zuviel", ConnectionProtocol::Ftps))
        ),
        "invalidInput"
    );
}

#[test]
fn old_settings_without_connections_load_and_keep_working() {
    let f = fixture();
    std::fs::create_dir_all(f.root.path().join("config")).unwrap();
    std::fs::write(
        f.root.path().join("config/settings.json"),
        r##"{"version":1,"theme":"papier","accent":"#010203"}"##,
    )
    .unwrap();
    let loaded = f.state.load_settings();
    assert_eq!(loaded.settings.theme, "papier");
    assert!(f.state.connections_list().is_empty());
    f.save(dto("Neu", ConnectionProtocol::Ftps));
    // saving the UI's settings keeps the profiles and their pins
    let mut settings = f.state.load_settings().settings;
    settings.font_size = 20;
    f.state.save_settings(&settings).unwrap();
    assert_eq!(f.state.connections_list().len(), 1);
    assert_eq!(f.state.load_settings().settings.font_size, 20);
}

#[test]
fn a_trust_answer_for_a_profile_edited_meanwhile_is_rejected_and_connects_nothing() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    let ConnectOutcomeDto::NeedsTrust { fingerprint, .. } = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap()
    else {
        panic!("expected a trust question");
    };
    // The answer is already running (question taken) when the editor window saves another
    // user; a save alone would void the question, so put it back to model that window.
    let pending = lock(&f.state.connections.pending).remove(&id).unwrap();
    let mut edited = ConnectionProfileDto::from(f.state.profile(&id).unwrap());
    edited.user = "someone-else".into();
    f.state.connection_save(edited).unwrap();
    lock(&f.state.connections.pending).insert(id.clone(), pending);
    let err = f
        .state
        .connection_trust(&id, TrustDecisionDto::Always, &fingerprint)
        .unwrap_err();
    assert_eq!(err.kind, "invalidInput");
    assert_eq!(err.message, "Das Verbindungsprofil wurde geändert");
    assert!(f.state.connections_list()[0].connection_id.is_none());
    assert!(lock(&f.state.connections.pending).is_empty());
    assert!(
        f.state.profile(&id).unwrap().pins.is_empty(),
        "nothing pinned"
    );
}

#[test]
fn connect_asks_first_trusts_exactly_the_shown_fingerprint_and_pins_it() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    let outcome = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    let ConnectOutcomeDto::NeedsTrust {
        fingerprint,
        kind: trust_kind,
        changed,
        ..
    } = outcome
    else {
        panic!("{outcome:?}")
    };
    assert_eq!(fingerprint, "07".repeat(32));
    assert_eq!(trust_kind, "unknownIssuer");
    assert!(!changed);
    assert!(f.state.connections_list()[0].connection_id.is_none());
    // a different fingerprint is refused and ends the question
    assert_eq!(
        kind(
            f.state
                .connection_trust(&id, TrustDecisionDto::Always, &"08".repeat(32))
        ),
        "invalidInput"
    );
    assert_eq!(
        kind(
            f.state
                .connection_trust(&id, TrustDecisionDto::Always, &fingerprint)
        ),
        "invalidInput",
        "the question was consumed"
    );
    assert!(f.state.connections_list()[0].pins.is_empty());
    // ask again, confirm with the shown (differently written) fingerprint
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    let shown = fingerprint.to_uppercase();
    let connected = f
        .state
        .connection_trust(&id, TrustDecisionDto::Always, &shown)
        .unwrap();
    assert!(matches!(connected, ConnectOutcomeDto::Connected { .. }));
    let entry = &f.state.connections_list()[0];
    assert!(entry.connected);
    assert_eq!(entry.pins.len(), 1);
    assert_eq!(entry.pins[0].sha256, fingerprint);
    // pinned: after disconnecting, connecting needs no question
    f.state.connection_disconnect(&id).unwrap();
    assert!(!f.state.connections_list()[0].connected);
    let again = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert!(matches!(again, ConnectOutcomeDto::Connected { .. }));
    // connecting a connected profile gives the same connection back
    let same = f.state.connection_connect(&id, None, None).unwrap();
    assert_eq!(same, again);
}

#[test]
fn trust_once_is_not_stored_and_asks_again_next_time() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    let fingerprint = "07".repeat(32);
    let once = f
        .state
        .connection_trust(&id, TrustDecisionDto::Once, &fingerprint)
        .unwrap();
    assert!(matches!(once, ConnectOutcomeDto::Connected { .. }));
    assert!(f.state.connections_list()[0].pins.is_empty());
    f.state.connection_disconnect(&id).unwrap();
    assert!(matches!(
        f.state
            .connection_connect(&id, Some(PW.into()), None)
            .unwrap(),
        ConnectOutcomeDto::NeedsTrust { .. }
    ));
}

#[test]
fn a_changed_certificate_is_shown_and_never_connected_until_trust_is_reset() {
    let f = fixture();
    let (id, _) = f.connect_ftps();
    f.state.connection_disconnect(&id).unwrap();
    f.ftp.state().cert.as_mut().unwrap().sha256 = [9; 32];
    let outcome = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert_eq!(
        outcome,
        ConnectOutcomeDto::PinMismatch {
            old: "07".repeat(32),
            new: "09".repeat(32)
        }
    );
    assert!(!f.state.connections_list()[0].connected);
    assert!(f.state.router.remote_ids().is_empty());
    // no way to confirm it
    assert_eq!(
        kind(
            f.state
                .connection_trust(&id, TrustDecisionDto::Always, &"09".repeat(32))
        ),
        "invalidInput"
    );
    // the deliberate step: reset trust, then the new key is asked about
    f.state.connection_reset_trust(&id).unwrap();
    assert!(f.state.connections_list()[0].pins.is_empty());
    assert!(matches!(
        f.state
            .connection_connect(&id, Some(PW.into()), None)
            .unwrap(),
        ConnectOutcomeDto::NeedsTrust { .. }
    ));
}

#[test]
fn retained_reconnect_cannot_repin_after_reset_trust() {
    let f = fixture();
    let (id, root) = f.connect_ftps();
    f.ftp.mkdirs("/pub");
    f.ftp.disconnect_everybody();
    // A successful reconnect must not recreate a pending TrustAlways write.
    assert!(f.state.list(&format!("{root}pub")).is_ok());
    f.state.connection_reset_trust(&id).unwrap();
    f.ftp.disconnect_everybody();
    f.ftp.mkdirs("/uncached");
    assert!(f.state.list(&format!("{root}uncached")).is_err());
    assert!(f.state.connections_list()[0].pins.is_empty());
    f.state.connection_disconnect(&id).unwrap();
    assert!(matches!(
        f.state
            .connection_connect(&id, Some(PW.into()), None)
            .unwrap(),
        ConnectOutcomeDto::NeedsTrust { .. }
    ));
}

#[test]
fn an_expired_certificate_is_an_error_not_a_question() {
    let f = fixture();
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Expired;
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    let error = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap_err();
    assert_eq!(error.kind, "trust");
}

#[test]
fn an_empty_webdav_base_path_means_the_server_root() {
    assert_eq!(super::webdav_base_path(""), "/");
    assert_eq!(super::webdav_base_path("  "), "/");
    assert_eq!(super::webdav_base_path("/dav"), "/dav");
    assert_eq!(super::webdav_base_path("dav/files"), "/dav/files");
}

#[test]
fn a_wrong_password_is_an_auth_error_and_leaves_nothing_open() {
    let f = fixture();
    f.ftp.state().echo_password = true;
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    let fp = "07".repeat(32);
    f.state
        .connection_connect(&id, Some("falsch-XYZ".into()), None)
        .unwrap();
    let error = f
        .state
        .connection_trust(&id, TrustDecisionDto::Always, &fp)
        .unwrap_err();
    assert_eq!(error.kind, "auth");
    assert!(!error.message.contains("falsch-XYZ"));
    assert!(!f.state.connections_list()[0].connected);
    assert!(f.state.router.remote_ids().is_empty());
}

#[test]
fn plain_ftp_needs_the_confirmation_flag_to_connect() {
    let f = fixture();
    let mut d = dto("Alt", ConnectionProtocol::Ftp);
    let id = f.save(d.clone());
    assert_eq!(
        kind(f.state.connection_connect(&id, Some(PW.into()), None)),
        "invalidInput"
    );
    d.id = id.clone();
    d.allow_plaintext = true;
    f.state.connection_save(d).unwrap();
    let connected = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert!(matches!(connected, ConnectOutcomeDto::Connected { .. }));
}

#[test]
fn sftp_asks_about_a_new_host_key_and_refuses_a_changed_one() {
    let f = fixture();
    let id = f.save(dto("SFTP", ConnectionProtocol::Sftp));
    let ConnectOutcomeDto::NeedsTrust {
        fingerprint,
        key_type,
        kind: trust_kind,
        ..
    } = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(trust_kind, "newHostKey");
    assert_eq!(key_type.as_deref(), Some("ssh-ed25519"));
    assert!(matches!(
        f.state
            .connection_trust(&id, TrustDecisionDto::Always, &fingerprint)
            .unwrap(),
        ConnectOutcomeDto::Connected { .. }
    ));
    f.state.connection_disconnect(&id).unwrap();
    f.sftp.state().host_key = HostKey::ed25519(2);
    assert!(matches!(
        f.state
            .connection_connect(&id, Some(PW.into()), None)
            .unwrap(),
        ConnectOutcomeDto::PinMismatch { .. }
    ));
    f.sftp.state().host_key = HostKey {
        signature_algorithm: "ssh-dss".into(),
        key_type: "ssh-dss".into(),
        blob: vec![1; 20],
    };
    f.state.connection_reset_trust(&id).unwrap();
    assert_eq!(
        kind(f.state.connection_connect(&id, Some(PW.into()), None)),
        "algorithmNotAllowed"
    );
}

#[test]
fn the_password_appears_nowhere() {
    let f = fixture();
    f.ftp.state().echo_in_errors = Some(PW.into());
    let (id, root) = f.connect_ftps();
    f.ftp.put("/dir/a.txt", b"hello");
    let mut seen: Vec<String> = Vec::new();
    seen.push(format!("{:?}", f.state.connections_list()));
    seen.push(serde_json::to_string(&f.state.connections_list()).unwrap());
    seen.push(format!("{:?}", f.state.list(&format!("{root}dir"))));
    seen.push(format!("{:?}", f.state.list(&format!("{}nix", root))));
    seen.push(format!("{:?}", f.state.file_info(&format!("{root}nix"))));
    seen.push(format!("{:?}", f.state.make_dir(&root, "x")));
    seen.push(format!("{:?}", f.state.rename(&format!("{root}nix"), "y")));
    seen.push(f.settings_text());
    // the stored secret path as well
    f.state
        .connection_save({
            let mut d = f.state.connections_list()[0].profile.clone();
            d.save_secret = true;
            d
        })
        .unwrap();
    f.state.secret_set(&id, PW.into()).unwrap();
    seen.push(format!("{:?}", f.state.connections_list()));
    seen.push(f.settings_text());
    f.state.connection_disconnect(&id).unwrap();
    seen.push(format!("{:?}", f.state.list(&format!("{root}dir"))));
    for event in f.events.try_iter() {
        seen.push(format!("{event:?}"));
    }
    for text in seen {
        assert!(!text.contains(PW), "{text}");
    }
    // the same for a failed login with an echoing server
    let id2 = f.save(dto("Zwei", ConnectionProtocol::Ftps));
    f.ftp.state().echo_password = true;
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Valid;
    let error = f
        .state
        .connection_connect(&id2, Some("other-secret-9".into()), None)
        .unwrap_err();
    assert!(!format!("{error:?}").contains("other-secret-9"));
}

#[test]
fn listing_never_probes_the_keychain_and_missing_passphrases_stop_before_transport() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let f = fixture_with_hooks(
        None,
        Some(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })),
    );
    let mut d = dto("Key", ConnectionProtocol::Sftp);
    d.save_secret = true;
    d.auth = AuthDto::KeyFile {
        path: "/home/u/.ssh/id".into(),
    };
    let id = f.save(d);
    calls.store(0, Ordering::SeqCst);
    for _ in 0..2 {
        assert!(!f.state.connections_list()[0].secret_set);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        kind(f.state.connection_connect(&id, None, None)),
        "needsPassword"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn session_warning_only_on_a_requested_write_that_falls_back() {
    let f = fixture();
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Valid;
    let mut d = dto("Saved", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d);
    let other = f.save(dto("Unsaved", ConnectionProtocol::Ftps));
    drain_events(&f);
    f.state.secret_set(&id, PW.into()).unwrap();
    f.keychain.set_broken(true);
    f.state
        .connection_connect(&other, Some(PW.into()), None)
        .unwrap();
    assert!(drain_events(&f).is_empty());
    f.state.secret_set(&id, PW.into()).unwrap();
    assert_eq!(drain_events(&f), [CoreEventDto::SecretSessionOnly]);
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert_eq!(drain_events(&f), [CoreEventDto::SecretSessionOnly]);
    // Nothing typed, nothing lost.
    f.state.secret_set(&id, String::new()).unwrap();
    assert!(drain_events(&f).is_empty());
}

#[test]
fn session_warning_waits_for_trust() {
    let f = fixture();
    let mut d = dto("Saved", ConnectionProtocol::Sftp);
    d.save_secret = true;
    let id = f.save(d);
    f.keychain.set_broken(true);
    drain_events(&f);
    let ConnectOutcomeDto::NeedsTrust { fingerprint, .. } = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap()
    else {
        panic!("expected host key confirmation");
    };
    assert!(drain_events(&f).is_empty());
    f.state
        .connection_trust(&id, TrustDecisionDto::Once, &fingerprint)
        .unwrap();
    assert_eq!(drain_events(&f), [CoreEventDto::SecretSessionOnly]);
}

#[test]
fn secrets_go_to_the_keychain_or_fall_back_to_the_session() {
    let f = fixture();
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Valid;
    let mut d = dto("FTPS", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d);
    let connected = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    let ConnectOutcomeDto::Connected { secret_store, .. } = connected else {
        panic!()
    };
    assert_eq!(secret_store, SecretStoreDto::Keychain);
    assert_eq!(f.keychain.keys(), [format!("dualfile:{id}")]);
    let entry = &f.state.connections_list()[0];
    assert!(!entry.secret_set);
    assert_eq!(entry.secret_store, SecretStoreDto::None);
    // the stored one is used without typing it again
    f.state.connection_disconnect(&id).unwrap();
    assert!(matches!(
        f.state.connection_connect(&id, None, None).unwrap(),
        ConnectOutcomeDto::Connected { .. }
    ));
    // clearing removes it
    f.state.secret_clear(&id).unwrap();
    assert!(f.keychain.keys().is_empty());
    assert!(!f.state.connections_list()[0].secret_set);
    // a broken keychain: session memory only, never on disk
    f.keychain.set_broken(true);
    assert_eq!(
        f.state.secret_set(&id, PW.into()).unwrap(),
        SecretStoreDto::Session
    );
    let entry = &f.state.connections_list()[0];
    assert!(entry.secret_set);
    assert_eq!(entry.secret_store, SecretStoreDto::Session);
    f.keychain.set_broken(false);
    assert!(f.keychain.keys().is_empty());
    f.state.connection_disconnect(&id).unwrap();
    assert!(matches!(
        f.state.connection_connect(&id, None, None).unwrap(),
        ConnectOutcomeDto::Connected { .. }
    ));
    assert!(!f.settings_text().contains(PW));
    // without a stored or typed secret the login fails
    f.state.connection_disconnect(&id).unwrap();
    f.state.secret_clear(&id).unwrap();
    assert_eq!(
        kind(f.state.connection_connect(&id, None, None)),
        "needsPassword"
    );
}

#[test]
fn switching_save_secret_off_removes_the_stored_secret() {
    let f = fixture();
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Valid;
    let mut d = dto("FTPS", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d.clone());
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    f.state.connection_disconnect(&id).unwrap();
    assert_eq!(f.keychain.keys(), [format!("dualfile:{id}")]);
    d.id = id.clone();
    d.save_secret = false;
    let entry = f.state.connection_save(d).unwrap();
    assert!(!entry.secret_set);
    assert!(f.keychain.keys().is_empty());
    // the connect asks for a password again instead of using an old one
    assert_eq!(kind(f.state.connection_connect(&id, None, None)), "auth");
}

#[test]
fn a_keychain_that_keeps_the_secret_stops_switching_save_secret_off() {
    let f = fixture();
    let mut d = dto("FTPS", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d.clone());
    f.state.secret_set(&id, PW.into()).unwrap();
    f.keychain.set_broken(true);
    d.id = id.clone();
    d.save_secret = false;
    let error = f.state.connection_save(d).unwrap_err();
    assert_eq!(error.kind, "secretRemovalFailed");
    assert!(!error.message.contains(PW));
    // the profile still says "save the password"
    f.keychain.set_broken(false);
    assert!(f.state.profile(&id).unwrap().save_secret);
    assert_eq!(f.keychain.keys(), [format!("dualfile:{id}")]);
}

#[test]
fn clearing_a_secret_that_cannot_be_removed_reports_it() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    f.state.secret_set(&id, PW.into()).unwrap();
    f.keychain.set_broken(true);
    let error = f.state.secret_clear(&id).unwrap_err();
    assert_eq!(error.kind, "secretRemovalFailed");
    assert!(!error.message.contains(PW));
    f.keychain.set_broken(false);
    f.state.secret_clear(&id).unwrap();
    assert!(f.keychain.keys().is_empty());
}

#[test]
fn deleting_a_profile_preserves_it_when_keychain_removal_fails() {
    let f = fixture();
    let mut d = dto("FTPS", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d);
    f.state.secret_set(&id, PW.into()).unwrap();
    f.keychain.set_broken(true);
    assert_eq!(kind(f.state.connection_delete(&id)), "secretRemovalFailed");
    assert!(f.state.profile(&id).is_ok());
    f.keychain.set_broken(false);
    assert_eq!(f.keychain.keys(), [format!("dualfile:{id}")]);
    f.state.connection_delete(&id).unwrap();
    assert!(f.keychain.keys().is_empty());
    assert_eq!(kind(f.state.connection_delete(&id)), "notFound");
}

#[test]
fn deleting_a_profile_without_saved_secret_ignores_a_broken_keychain() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    f.keychain.set_broken(true);
    f.state.connection_delete(&id).unwrap();
    assert_eq!(kind(f.state.connection_delete(&id)), "notFound");
}

#[test]
fn deleting_a_connecting_profile_is_refused() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    lock(&f.state.connections.connecting).insert(id.clone(), super::ProfileUse::Connect);
    assert_eq!(kind(f.state.connection_delete(&id)), "invalidInput");
    assert!(f.state.profile(&id).is_ok());
}

#[test]
fn deleting_a_profile_removes_its_connection_secret_and_question() {
    let f = fixture();
    f.ftp.state().cert.as_mut().unwrap().chain = ChainStatus::Valid;
    let mut d = dto("FTPS", ConnectionProtocol::Ftps);
    d.save_secret = true;
    let id = f.save(d);
    let ConnectOutcomeDto::Connected { root, .. } = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(f.keychain.keys().len(), 1);
    f.state.connection_delete(&id).unwrap();
    assert!(f.keychain.keys().is_empty());
    assert!(f.state.router.remote_ids().is_empty());
    assert_eq!(kind(f.state.list(&root)), "disconnected");
    assert!(f.state.connections.pending.lock().unwrap().is_empty());
}

#[test]
fn remote_tabs_load_disconnected_and_nothing_connects_by_itself() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    let mut settings = f.state.load_settings().settings;
    settings.session.windows[0].tabs[0].path = format!("conn:{id}!/home");
    settings.bookmarks.push(crate::convert::BookmarkDto {
        name: "Server".into(),
        path: format!("conn:{id}!/pub"),
        color: "#112233".into(),
        order: 0,
    });
    f.state.save_settings(&settings).unwrap();
    let again = f.state.load_settings().settings;
    assert_eq!(
        again.session.windows[0].tabs[0].path,
        format!("conn:{id}!/home")
    );
    assert_eq!(
        kind(f.state.list(&format!("conn:{id}!/home"))),
        "disconnected"
    );
    assert_eq!(f.ftp.state().connects, 0);
    assert_eq!(f.sftp.state().connects, 0);
    // a running connection's location is never written into the settings
    let mut bad = again.clone();
    bad.session.windows[0].tabs[0].path = "ftp:c1-abc!/x".into();
    assert_eq!(kind(f.state.save_settings(&bad)), "invalidSettings");
    let mut forged = again;
    forged.session.windows[0].tabs[0].path = "conn:P!/..".into();
    assert_eq!(kind(f.state.save_settings(&forged)), "invalidSettings");
}

#[test]
fn profile_paths_resolve_on_the_open_connection() {
    let f = fixture();
    let (id, root) = f.connect_ftps();
    f.ftp.put("/pub/a.txt", b"abc");
    let by_profile = f.state.list(&format!("conn:{id}!/pub")).unwrap();
    let by_connection = f.state.list(&format!("{root}pub").replace("//", "/")).ok();
    assert_eq!(by_profile.entries.len(), 1);
    assert!(by_profile.path.starts_with("ftp:"));
    let _ = by_connection;
    f.state.connection_disconnect(&id).unwrap();
    assert_eq!(
        kind(f.state.list(&format!("conn:{id}!/pub"))),
        "disconnected"
    );
}

#[test]
fn copy_works_in_both_directions_as_jobs() {
    let f = fixture();
    let (_, root) = f.connect_ftps();
    let base = root.trim_end_matches('/').to_owned();
    f.ftp.put("/down/a.txt", b"vom-server");
    std::fs::create_dir_all(f.root.path().join("ziel")).unwrap();
    let job = f
        .state
        .copy(&[format!("{base}/down/a.txt")], &f.local("ziel"))
        .unwrap();
    assert_eq!(f.wait(job), JobState::Done);
    assert_eq!(std::fs::read(f.local("ziel/a.txt")).unwrap(), b"vom-server");
    assert!(f
        .state
        .jobs()
        .iter()
        .any(|j| j.name == "Herunterladen: a.txt"));
    std::fs::write(f.local("hoch.txt"), "zum-server").unwrap();
    f.ftp
        .state()
        .nodes
        .insert("/up".into(), dualfile_remote::fake::Node::Dir);
    let job = f
        .state
        .copy(&[f.local("hoch.txt")], &format!("{base}/up"))
        .unwrap();
    assert_eq!(f.wait(job), JobState::Done);
    assert_eq!(f.ftp.get("/up/hoch.txt").unwrap(), b"zum-server");
    let history = f.state.undo_list();
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].location.as_deref(), Some("FTPS"));
    let json = serde_json::to_string(&history).unwrap();
    assert!(!json.contains(PW) && !json.contains("password") && !json.contains("privateKey"));
    // FTP cannot prove later that the file still is this upload.
    assert_eq!(history[0].blocked, Some("noRevision"));
    assert!(!f.state.undo_run(history[0].id).ok);
    assert!(f.ftp.exists("/up/hoch.txt"));
    assert!(f
        .state
        .jobs()
        .iter()
        .any(|j| j.name == "Hochladen: hoch.txt"));
    // the refreshed folder is announced in the UI form
    let events: Vec<_> = f.events.try_iter().collect();
    assert!(events.contains(&CoreEventDto::DirChanged {
        path: format!("{base}/up")
    }));
    // a missing destination folder on the server is refused up front
    assert_eq!(
        kind(
            f.state
                .copy(&[f.local("hoch.txt")], &format!("{base}/fehlt"))
        ),
        "notFound"
    );
}

#[test]
fn rename_mkdir_and_move_work_on_a_server() {
    let f = fixture();
    let (_, root) = f.connect_ftps();
    let base = root.trim_end_matches('/').to_owned();
    f.ftp.put("/w/a.txt", b"1");
    let renamed = f.state.rename(&format!("{base}/w/a.txt"), "b.txt").unwrap();
    assert_eq!(renamed.new_path, format!("{base}/w/b.txt"));
    assert!(f.ftp.exists("/w/b.txt") && !f.ftp.exists("/w/a.txt"));
    let made = f.state.make_dir(&format!("{base}/w"), "sub").unwrap();
    assert_eq!(made, format!("{base}/w/sub"));
    let job = f
        .state
        .move_items(&[format!("{base}/w/b.txt")], &format!("{base}/w/sub"))
        .unwrap();
    assert_eq!(f.wait(job), JobState::Done);
    assert!(f.ftp.exists("/w/sub/b.txt") && !f.ftp.exists("/w/b.txt"));
    let history = f.state.undo_list();
    assert_eq!(history.len(), 3);
    for entry in history {
        let result = f.state.undo_run(entry.id);
        assert!(result.ok, "{result:?}");
    }
    assert!(f.ftp.exists("/w/a.txt") && !f.ftp.exists("/w/sub"));
    let log = f.ftp.log();
    let rename = log.iter().rposition(|s| s == "RNFR /w/b.txt").unwrap();
    assert_eq!(log[rename - 1], "MLST /w/a.txt");
}

#[test]
fn delete_plans_on_a_server_are_bound_to_that_connection() {
    let f = fixture();
    let (id, root) = f.connect_ftps();
    let base = root.trim_end_matches('/').to_owned();
    f.ftp.put("/d/x.txt", b"x");
    f.ftp.put("/d/y.txt", b"y");
    let plan = f.state.plan_delete(&[format!("{base}/d/x.txt")]).unwrap();
    let input = DeletePlanInput {
        token: plan.token.clone(),
    };
    // the connection is closed and opened again (another connection id): refused
    f.state.connection_disconnect(&id).unwrap();
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert_eq!(
        kind(f.state.delete_permanent(&input, &plan.token)),
        "invalidToken"
    );
    assert!(f.ftp.exists("/d/x.txt"));
    // a fresh plan on the new connection works exactly once
    let new_root = match f.state.connections_list()[0].root.clone() {
        Some(root) => root.trim_end_matches('/').to_owned(),
        None => panic!(),
    };
    let plan = f
        .state
        .plan_delete(&[format!("{new_root}/d/x.txt")])
        .unwrap();
    let input = DeletePlanInput {
        token: plan.token.clone(),
    };
    let job = f.state.delete_permanent(&input, &plan.token).unwrap();
    assert_eq!(f.wait(job), JobState::Done);
    assert!(!f.ftp.exists("/d/x.txt") && f.ftp.exists("/d/y.txt"));
    let entry = f.state.undo_list().remove(0);
    assert_eq!(entry.blocked, Some("noTrash"));
    assert!(!f.state.undo_run(entry.id).ok);
    assert_eq!(
        kind(f.state.delete_permanent(&input, &plan.token)),
        "invalidToken"
    );
}

#[test]
fn servers_have_no_trash_no_pack_target_no_sync_target() {
    let f = fixture();
    let (_, root) = f.connect_ftps();
    let base = root.trim_end_matches('/').to_owned();
    f.ftp.put("/t/a.txt", b"a");
    let item = format!("{base}/t/a.txt");
    assert_eq!(
        kind(f.state.trash(std::slice::from_ref(&item))),
        "unsupported"
    );
    assert_eq!(
        kind(f.state.restore_from_trash(std::slice::from_ref(&item))),
        "unsupported"
    );
    // Opening a remote file externally is supported now (it is copied locally first and
    // handed to xdg-open); that path is covered without launching a desktop app by the
    // `fetch_remote_to_temp` and `remote_open_*` unit tests in `state.rs`.
    assert!(
        f.ftp.exists("/t/a.txt"),
        "nothing was deleted as a replacement"
    );
    // pack: remote source fine, remote destination refused
    let pack = f.state.pack_archive(
        std::slice::from_ref(&item),
        &format!("{base}/t"),
        "x.zip",
        crate::convert::PackFormatDto::Zip,
    );
    assert_eq!(kind(pack), "unsupported");
    std::fs::create_dir_all(f.root.path().join("out")).unwrap();
    let job = f
        .state
        .pack_archive(
            &[item],
            &f.local("out"),
            "x.zip",
            crate::convert::PackFormatDto::Zip,
        )
        .unwrap();
    assert_eq!(f.wait(job), JobState::Done);
    assert!(f.root.path().join("out/x.zip").exists());
    // sync: server as target is refused, a plan to a local target from the server works
    std::fs::create_dir_all(f.root.path().join("l")).unwrap();
    let opts = crate::compare::CompareOptionsDto::default();
    let compare = f
        .state
        .compare_dirs(&f.local("l"), &format!("{base}/t"), &opts)
        .unwrap();
    assert_eq!(f.wait(compare), JobState::Done);
    let sync = f.state.plan_sync(
        compare,
        crate::compare::SyncModeDto::LeftToRight,
        &crate::compare::SyncOptionsDto::default(),
        None,
    );
    assert_eq!(kind(sync), "unsupported");
    let back = f.state.plan_sync(
        compare,
        crate::compare::SyncModeDto::RightToLeft,
        &crate::compare::SyncOptionsDto::default(),
        None,
    );
    assert!(back.is_ok(), "{back:?}");
}

#[test]
fn a_lost_connection_answers_disconnected_instead_of_crashing() {
    let f = fixture();
    let (id, root) = f.connect_ftps();
    f.ftp.put("/q/a.txt", b"a");
    assert!(f.state.list(&format!("{root}q")).is_ok());
    f.state.connection_disconnect(&id).unwrap();
    for result in [
        kind(f.state.list(&format!("{root}q"))),
        kind(f.state.file_info(&format!("{root}q/a.txt"))),
        kind(f.state.read_block(&format!("{root}q/a.txt"), 0, 10)),
        kind(f.state.make_dir(&root, "n")),
        kind(f.state.rename(&format!("{root}q/a.txt"), "b")),
        kind(f.state.plan_delete(&[format!("{root}q/a.txt")])),
        kind(f.state.copy(&[format!("{root}q/a.txt")], &f.local(""))),
    ] {
        assert_eq!(result, "disconnected");
    }
    assert!(f.state.watch(&[format!("{root}q")]).is_ok());
}

#[test]
fn watching_skips_server_locations() {
    let f = fixture();
    let id = f.save(dto("FTPS", ConnectionProtocol::Ftps));
    assert!(f
        .state
        .watch(&[
            "ftp:c1-00000!/x".to_owned(),
            format!("conn:{id}!/y"),
            f.local("home")
        ])
        .is_ok());
}

#[test]
fn remote_undo_cannot_follow_a_reconnected_profile() {
    let f = fixture();
    let (id, root) = f.connect_ftps();
    f.state.make_dir(&root, "made").unwrap();
    let entry = f.state.undo_list().remove(0);
    f.state.connection_disconnect(&id).unwrap();
    f.state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap();
    assert_eq!(f.state.undo_list()[0].blocked, Some("disconnected"));
    assert!(!f.state.undo_run(entry.id).ok);
    assert!(f.ftp.exists("/made"));
}

#[test]
fn a_changed_login_ends_the_running_session_and_keeps_the_pins() {
    let f = fixture();
    let (id, _) = f.connect_ftps();
    let old = f.state.connections_list()[0].connection_id.clone().unwrap();
    let mut edited = ConnectionProfileDto::from(f.state.profile(&id).unwrap());
    edited.user = "someone-else".into();
    let entry = f.state.connection_save(edited).unwrap();
    assert!(!entry.connected && entry.connection_id.is_none());
    assert!(f.state.router.remote_ids().is_empty());
    assert!(!f.state.profile(&id).unwrap().pins.is_empty());
    // The next connect is a new session, not the old user's.
    f.ftp.state().user = "someone-else".into();
    let ConnectOutcomeDto::Connected { connection_id, .. } = f
        .state
        .connection_connect(&id, Some(PW.into()), None)
        .unwrap()
    else {
        panic!("expected a connection")
    };
    assert_ne!(connection_id, old);
}

#[test]
fn a_changed_login_drops_the_saved_password() {
    let f = fixture();
    let mut d = dto("Saved", ConnectionProtocol::Ftps);
    d.save_secret = true;
    d.id = f.save(d.clone());
    f.state.secret_set(&d.id, PW.into()).unwrap();
    // an unchanged login keeps the password
    assert!(f.state.connection_save(d.clone()).unwrap().secret_set);
    d.user = "someone-else".into();
    assert!(!f.state.connection_save(d).unwrap().secret_set);
}

#[test]
fn a_changed_key_file_ends_the_running_sftp_session() {
    let f = fixture();
    let mut d = dto("SFTP", ConnectionProtocol::Sftp);
    d.id = f.save(d.clone());
    let ConnectOutcomeDto::NeedsTrust { fingerprint, .. } = f
        .state
        .connection_connect(&d.id, Some(PW.into()), None)
        .unwrap()
    else {
        panic!("expected a trust question")
    };
    f.state
        .connection_trust(&d.id, TrustDecisionDto::Always, &fingerprint)
        .unwrap();
    assert!(f.state.connections_list()[0].connected);
    d.auth = AuthDto::KeyFile {
        path: "/home/u/.ssh/id".into(),
    };
    assert!(!f.state.connection_save(d).unwrap().connected);
    assert!(f.state.router.remote_ids().is_empty());
}

#[test]
fn renaming_and_other_cosmetic_changes_keep_the_session() {
    let f = fixture();
    let (id, _) = f.connect_ftps();
    let old = f.state.connections_list()[0].connection_id.clone();
    let mut edited = ConnectionProfileDto::from(f.state.profile(&id).unwrap());
    edited.name = "Umbenannt".into();
    edited.host = edited.host.to_uppercase();
    edited.start_folder = Some("/sub".into());
    edited.save_secret = true;
    let entry = f.state.connection_save(edited).unwrap();
    assert!(entry.connected);
    assert_eq!(entry.connection_id, old);
}

#[test]
fn every_session_field_counts_and_nothing_else() {
    use super::session_identity;
    use dualfile_core::connections::{ConnectionAuth, ConnectionProfile};
    type Change = fn(&mut ConnectionProfile);
    let base = ConnectionProfile::default();
    let differs = |change: Change| {
        let mut other = base.clone();
        change(&mut other);
        session_identity(&base) != session_identity(&other)
    };
    let session: [(&str, Change); 14] = [
        ("protocol", |p| p.protocol = ConnectionProtocol::Smb),
        ("transport", |p| p.transport = SshTransport::Openssh),
        ("host", |p| p.host = "other".into()),
        ("port", |p| p.port = 990),
        ("user", |p| p.user = "other".into()),
        ("auth", |p| {
            p.auth = ConnectionAuth::KeyFile { path: "/k".into() }
        }),
        ("tls", |p| p.tls = ConnectionTls::Implicit),
        ("share", |p| p.share = "other".into()),
        ("domain", |p| p.domain = "other".into()),
        ("guest", |p| p.guest = true),
        ("export", |p| p.export = "/other".into()),
        ("uid", |p| p.uid = 1),
        ("gid", |p| p.gid = 1),
        ("system_url", |p| p.system_url = Some("smb://x/".into())),
    ];
    for (field, change) in session {
        assert!(differs(change), "{field}");
    }
    let cosmetic: [(&str, Change); 4] = [
        ("name", |p| p.name = "other".into()),
        ("start_folder", |p| p.start_folder = Some("/x".into())),
        ("save_secret", |p| p.save_secret = true),
        ("allow_plaintext", |p| p.allow_plaintext = true),
    ];
    for (field, change) in cosmetic {
        assert!(!differs(change), "{field}");
    }
}

#[test]
fn webdav_downgrade_drops_the_saved_password() {
    let f = fixture();
    let mut d = dto("Saved", ConnectionProtocol::Webdav);
    d.tls = ConnectionTls::Explicit;
    d.port = 8443;
    d.share = "/dav".into();
    d.save_secret = true;
    d.id = f.save(d.clone());
    f.state.secret_set(&d.id, PW.into()).unwrap();
    d.tls = ConnectionTls::None;
    d.allow_plaintext = true;
    assert!(!f.state.connection_save(d).unwrap().secret_set);
}

#[test]
fn duplicate_name_keeps_the_saved_password_on_login_change() {
    let f = fixture();
    f.save(dto("Taken", ConnectionProtocol::Ftps));
    let mut d = dto("Saved", ConnectionProtocol::Ftps);
    d.save_secret = true;
    d.id = f.save(d.clone());
    f.state.secret_set(&d.id, PW.into()).unwrap();
    d.name = "Taken".into();
    d.user = "other".into();
    assert_eq!(kind(f.state.connection_save(d.clone())), "invalidInput");
    assert!(f
        .state
        .connections
        .vault
        .get(&super::secret_key(&d.id))
        .is_some());
}
