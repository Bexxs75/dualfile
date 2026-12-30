//! Commands for server connections: profiles, secrets, connect / trust / disconnect. Part of
//! `AppState`; DTOs and helpers live in `crate::connections`.
//!
//! Rules kept here: a password only enters through `connection_connect` / `secret_set` (as a
//! `Secret`), is never put into settings, events, errors or answers, and nothing connects
//! unless the user asked for it by command.

use super::{lock, AppState};
use crate::connections::{
    ftp_profile, normalize_fingerprint, pin_infos, pin_protocol, pin_to_entry, pin_to_remote,
    sftp_profile, ActiveConnection, ConnectOutcomeDto, ConnectionEntryDto, ConnectionProfileDto,
    DecisionConfirm, PendingTrust, ProfileUse, SecretStoreDto, SessionPins, TrustDecisionDto,
    MAX_SECRET_BYTES, TRUST_QUESTION_TTL,
};
use crate::convert::{connect_error, vpath_text, CoreEventDto, UiError};
use dualfile_core::connections::{
    name_key, new_profile_id, parse_profile_path, validate_connections, ConnectionProfile,
    ConnectionProtocol, ConnectionTls, SshTransport,
};
use dualfile_core::settings::{self, LoadOutcome, Settings};
use dualfile_core::vfs::VPath;
use dualfile_core::Error;
use dualfile_remote::manager::{ConnectError, ConnectionInfo};
use dualfile_remote::secret::Secret;
use dualfile_remote::secret_store::{secret_key, StoreKind};
use dualfile_remote::trust::{PinKey, PinStore, Protocol, TrustDecision, TrustError};
use std::time::Instant;

fn not_found_profile() -> UiError {
    UiError::new("notFound", "Das Verbindungsprofil gibt es nicht")
}

/// The keychain would not give up a stored secret. Fixed text: nothing of the secret or of the
/// keychain's own error goes in.
fn secret_removal_failed() -> UiError {
    UiError::new(
        "secretRemovalFailed",
        "Das gespeicherte Passwort konnte nicht aus dem Schlüsselbund entfernt werden",
    )
}

/// The WebDAV base path of a profile: empty means the server root, a missing leading slash is added.
fn webdav_base_path(share: &str) -> String {
    match share.trim() {
        "" => "/".into(),
        path if path.starts_with('/') => path.into(),
        path => format!("/{path}"),
    }
}

fn invalid(message: &str) -> UiError {
    UiError::new("invalidInput", message)
}

/// The profile as the UI shows it (no pins), for comparing against what the UI saw.
fn shown(profile: &ConnectionProfile) -> ConnectionProfileDto {
    ConnectionProfileDto::from(ConnectionProfile {
        pins: Vec::new(),
        ..profile.clone()
    })
}

/// What a running session was opened with. Everything counts except the listed cosmetic
/// fields, so a new profile field ends the session until it is excluded here on purpose.
/// (`start_folder` only picks where a connection opens; `allow_plaintext` only confirms `tls`.)
fn session_identity(profile: &ConnectionProfile) -> ConnectionProfile {
    ConnectionProfile {
        name: String::new(),
        start_folder: None,
        save_secret: false,
        allow_plaintext: false,
        pins: Vec::new(),
        host: profile.host.to_ascii_lowercase(),
        ..profile.clone()
    }
}

/// A stored password must not follow a login change or a downgrade to plaintext.
fn login_changed(old: &ConnectionProfile, new: &ConnectionProfile) -> bool {
    old.protocol != new.protocol
        || (old.tls != ConnectionTls::None && new.tls == ConnectionTls::None)
        || old.user != new.user
        || old.domain != new.domain
        || old.guest != new.guest
        || old.auth != new.auth
}

fn profile_changed() -> UiError {
    invalid("Das Verbindungsprofil wurde geändert")
}

/// Frees the "connecting" mark of a profile when the attempt ends, however it ends.
struct ConnectingGuard<'a> {
    state: &'a AppState,
    id: String,
}

impl Drop for ConnectingGuard<'_> {
    fn drop(&mut self) {
        lock(&self.state.connections.connecting).remove(&self.id);
    }
}

impl AppState {
    /// Caller holds settings_lock until the reservation is in place.
    fn reserve_profile(&self, id: &str, usage: ProfileUse) -> Result<ConnectingGuard<'_>, UiError> {
        let mut busy = lock(&self.connections.connecting);
        if busy.contains_key(id) {
            return Err(invalid("Die Verbindung wird gerade aufgebaut"));
        }
        busy.insert(id.to_owned(), usage);
        Ok(ConnectingGuard {
            state: self,
            id: id.to_owned(),
        })
    }

    /// The settings as stored; a file of a newer version is never touched.
    pub(super) fn load_for_update(&self) -> Result<Settings, UiError> {
        let (loaded, outcome) = self.load_core_settings();
        if let LoadOutcome::NewerVersion(_) = outcome {
            return Err(UiError::new(
                "unsupported",
                "Die Einstellungen stammen aus einer neueren Version und werden nicht verändert",
            ));
        }
        Ok(loaded)
    }

    fn profile(&self, id: &str) -> Result<ConnectionProfile, UiError> {
        let (loaded, _) = self.load_core_settings();
        loaded
            .connections
            .into_iter()
            .find(|profile| profile.id == id)
            .ok_or_else(not_found_profile)
    }

    /// `conn:<profile id>!<path>` -> the location on the profile's open connection.
    pub(super) fn resolve_profile_path(&self, raw: &str) -> Result<VPath, UiError> {
        let (profile_id, path) = parse_profile_path(raw)?;
        let info = lock(&self.connections.active)
            .get(&profile_id)
            .map(|active| active.info.clone());
        let Some(info) = info else {
            return Err(Error::Disconnected.into());
        };
        Ok(match info.protocol {
            Protocol::Smb => VPath::smb(&info.id, &path)?,
            Protocol::Nfs => VPath::nfs(&info.id, &path)?,
            Protocol::Webdav => VPath::webdav(&info.id, &path)?,
            Protocol::Sftp => VPath::sftp(&info.id, &path)?,
            Protocol::Ftps => VPath::ftp(&info.id, &path)?,
        })
    }

    pub(super) fn exclusion_profile(&self, runtime_id: &str) -> Option<String> {
        lock(&self.connections.active)
            .iter()
            .find_map(|(profile, active)| (active.info.id == runtime_id).then(|| profile.clone()))
    }

    /// Forgets connections the manager no longer has.
    fn prune_active(&self) {
        let backend = &self.connections.backend;
        lock(&self.connections.active).retain(|_, active| backend.is_connected(&active.info.id));
    }

    fn entry_for(&self, profile: &ConnectionProfile, probe_keychain: bool) -> ConnectionEntryDto {
        let active = lock(&self.connections.active).get(&profile.id).cloned();
        let mounted = if profile.protocol == ConnectionProtocol::System {
            profile
                .system_url
                .as_deref()
                .and_then(|url| dualfile_core::system_places::parse_url(url, "", ""))
                .and_then(|place| {
                    dualfile_core::system_places::mounted_path_bounded(
                        &place,
                        &dualfile_core::system_places::DiscoveryPaths::system(),
                    )
                })
                .map(|path| path.to_string_lossy().into_owned())
        } else {
            None
        };
        let key = secret_key(&profile.id);
        // The keychain is only asked for profiles that want a stored secret (asking can make
        // the system prompt for its password).
        let kind = if profile.protocol == ConnectionProtocol::System
            || profile.transport == SshTransport::Openssh
        {
            None
        } else {
            self.connections
                .vault
                .kind(&key, probe_keychain && profile.save_secret)
        };
        ConnectionEntryDto {
            profile: ConnectionProfileDto::from(ConnectionProfile {
                pins: Vec::new(),
                ..profile.clone()
            }),
            pins: pin_infos(profile),
            connected: mounted.is_some()
                || active
                    .as_ref()
                    .is_some_and(|a| self.connections.backend.is_live(&a.info.id)),
            connection_id: active.as_ref().map(|a| a.info.id.clone()),
            root: mounted.or_else(|| active.as_ref().map(|a| vpath_text(&a.info.root))),
            secret_set: kind.is_some(),
            secret_store: SecretStoreDto::from(kind),
        }
    }

    pub fn connections_list(&self) -> Vec<ConnectionEntryDto> {
        self.prune_active();
        let (loaded, _) = self.load_core_settings();
        loaded
            .connections
            .iter()
            .map(|profile| self.entry_for(profile, false))
            .collect()
    }

    /// Hosts of the saved profiles (nothing else), for hiding them in a shared log.
    pub fn connection_hosts(&self) -> Vec<String> {
        let (loaded, _) = self.load_core_settings();
        loaded
            .connections
            .into_iter()
            .map(|profile| profile.host)
            .filter(|host| !host.is_empty())
            .collect()
    }

    /// Creates (empty id) or changes a profile. Pins stay as they are as long as the server
    /// (protocol, host, port) is the same; the UI cannot set them. A change of anything the
    /// session was opened with (`session_identity`) ends the running connection.
    pub fn connection_save(
        &self,
        dto: ConnectionProfileDto,
    ) -> Result<ConnectionEntryDto, UiError> {
        let mut reserved = lock(&self.connections.settings_lock);
        let mut current = self.load_for_update()?;
        let mut profile = dto.into_profile();
        let existing = if profile.id.is_empty() {
            profile.id = new_profile_id(&current.connections);
            None
        } else {
            let found = current.connections.iter().position(|p| p.id == profile.id);
            Some(found.ok_or_else(not_found_profile)?)
        };
        let same_server = |old: &ConnectionProfile| {
            old.host.eq_ignore_ascii_case(&profile.host)
                && old.port == profile.port
                && pin_protocol(old) == pin_protocol(&profile)
        };
        let server_changed = existing.is_some_and(|i| !same_server(&current.connections[i]));
        if let Some(index) = existing {
            let old = &current.connections[index];
            if !server_changed
                || (old.protocol == ConnectionProtocol::Sftp
                    && profile.protocol == ConnectionProtocol::Sftp
                    && (old.transport == SshTransport::Openssh
                        || profile.transport == SshTransport::Openssh))
            {
                profile.pins = old.pins.clone();
            }
        }
        let name = name_key(&profile.name);
        if reserved.contains(&name) {
            return Err(invalid("Es gibt schon ein Profil mit diesem Namen"));
        }
        let session_changed = existing.is_some_and(|i| {
            session_identity(&current.connections[i]) != session_identity(&profile)
        });
        let new_login = existing.is_some_and(|i| login_changed(&current.connections[i], &profile));
        // "Save the password" switched off, or the profile now points at another server or
        // login: the stored password goes too, before the profile is written, so it never travels to a
        // server the user did not save it for. If the keychain refuses, the profile stays as it
        // was (still "save"), so it never claims a removal that did not happen. Only a profile
        // that had saved a secret gets here (deleting nothing is not an error either way).
        let clear_secret = existing.is_some_and(|i| current.connections[i].save_secret)
            && (!profile.save_secret || server_changed || new_login);
        let previous = match existing {
            Some(i) => Some(std::mem::replace(
                &mut current.connections[i],
                profile.clone(),
            )),
            None => {
                current.connections.push(profile.clone());
                None
            }
        };
        validate_connections(&current.connections).map_err(invalid)?;
        // Reserve this profile across potentially blocking keychain/backend calls.
        let _profile_guard = self.reserve_profile(&profile.id, ProfileUse::Edit)?;
        if clear_secret {
            // Reserve the validated name too, so another profile cannot take it mid-delete.
            reserved.insert(name.clone());
            drop(reserved);
            let removed = self.connections.vault.delete(&secret_key(&profile.id));
            reserved = lock(&self.connections.settings_lock);
            reserved.remove(&name);
            if !removed {
                return Err(secret_removal_failed());
            }
            current = self.load_for_update()?;
            let saved = current
                .connections
                .iter_mut()
                .find(|p| p.id == profile.id)
                .ok_or_else(profile_changed)?;
            if Some(&*saved) != previous.as_ref() {
                return Err(profile_changed());
            }
            *saved = profile.clone();
        }
        self.save_profiles_and_pins(&current)?;
        // The profile changed: an open question about its old fingerprint is void.
        lock(&self.connections.pending).remove(&profile.id);
        drop(reserved);
        if session_changed {
            self.drop_connection(&profile.id);
        }
        self.shared.sink.emit(CoreEventDto::ConnectionsChanged);
        Ok(self.entry_for(&profile, true))
    }

    /// Removes a profile together with its connection, its open trust question and its stored
    /// secret.
    pub fn connection_delete(&self, profile_id: &str) -> Result<(), UiError> {
        let _guard = lock(&self.connections.settings_lock);
        let current = self.load_for_update()?;
        let Some(existing) = current
            .connections
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
        else {
            return Err(not_found_profile());
        };
        let had_saved_secret = existing.save_secret;
        let _profile_guard = self.reserve_profile(profile_id, ProfileUse::Edit)?;
        drop(_guard);
        self.drop_connection(profile_id);
        lock(&self.connections.pending).remove(profile_id);
        // Keep the profile available for a retry if the keychain refuses removal. A profile
        // that never saved a secret has nothing in the keychain to lose, so an unavailable
        // keychain (no Secret Service) must not block deleting it.
        let removed = existing.protocol == ConnectionProtocol::System
            || self.connections.vault.delete(&secret_key(profile_id));
        if !removed && had_saved_secret {
            return Err(secret_removal_failed());
        }
        let _settings_guard = lock(&self.connections.settings_lock);
        let mut current = self.load_for_update()?;
        if current.connections.iter().find(|p| p.id == profile_id) != Some(&existing) {
            return Err(invalid("Das Verbindungsprofil wurde geändert"));
        }
        current.connections.retain(|p| p.id != profile_id);
        self.save_profiles_and_pins(&current)?;
        self.shared.sink.emit(CoreEventDto::ConnectionsChanged);
        Ok(())
    }

    fn drop_connection(&self, profile_id: &str) {
        let active = lock(&self.connections.active).remove(profile_id);
        if let Some(active) = active {
            self.connections.backend.disconnect(&active.info.id);
        }
    }

    pub fn connection_disconnect(&self, profile_id: &str) -> Result<(), UiError> {
        self.profile(profile_id)?;
        self.drop_connection(profile_id);
        lock(&self.connections.pending).remove(profile_id);
        Ok(())
    }

    /// Forgets the pinned fingerprints of the profile's server (every profile with the same
    /// server loses them, so the pin really is gone). A deliberate step of its own.
    pub fn connection_reset_trust(&self, profile_id: &str) -> Result<(), UiError> {
        let _guard = lock(&self.connections.settings_lock);
        let mut current = self.load_for_update()?;
        let target = current
            .connections
            .iter()
            .find(|p| p.id == profile_id)
            .cloned()
            .ok_or_else(not_found_profile)?;
        if target.transport == SshTransport::Openssh {
            return Err(invalid("OpenSSH verwaltet known_hosts selbst"));
        }
        let busy = lock(&self.connections.connecting);
        for profile in &mut current.connections {
            if pin_protocol(profile) == pin_protocol(&target) {
                let before = profile.pins.len();
                profile.pins.retain(|pin| {
                    !(pin.host.eq_ignore_ascii_case(&target.host) && pin.port == target.port)
                });
                if (profile.id == profile_id || profile.pins.len() != before)
                    && matches!(busy.get(&profile.id), Some(ProfileUse::Edit))
                {
                    return Err(invalid("Das Verbindungsprofil wird gerade geändert"));
                }
            }
        }
        drop(busy);
        self.save_profiles_and_pins(&current)?;
        if let Some(protocol) = pin_protocol(&target) {
            self.connections.pins.reset_generation(&PinKey::new(
                crate::connections::remote_protocol(protocol),
                &target.host,
                target.port,
            ));
        }
        lock(&self.connections.pending).remove(profile_id);
        // An open session still runs on the certificate that was just forgotten.
        self.drop_connection(profile_id);
        Ok(())
    }

    fn secret_from(text: String) -> Result<Secret, UiError> {
        if text.len() > MAX_SECRET_BYTES {
            return Err(invalid("Das Passwort ist zu lang"));
        }
        Ok(Secret::new(text))
    }

    pub fn secret_set(&self, profile_id: &str, secret: String) -> Result<SecretStoreDto, UiError> {
        let settings_guard = lock(&self.connections.settings_lock);
        let _guard = self.reserve_profile(profile_id, ProfileUse::Edit)?;
        let profile = self.profile(profile_id)?;
        drop(settings_guard);
        if profile.protocol == ConnectionProtocol::System
            || profile.transport == SshTransport::Openssh
        {
            return Err(invalid("OpenSSH speichert keine Antworten"));
        }
        let secret = Self::secret_from(secret)?;
        let kind = self.store_secret(&secret_key(profile_id), &secret);
        Ok(SecretStoreDto::from(Some(kind)))
    }

    fn store_secret(&self, key: &str, secret: &Secret) -> StoreKind {
        let kind = self.connections.vault.set(key, secret);
        // An empty secret (key file without passphrase) has nothing the user could lose.
        if kind == StoreKind::Session && !secret.expose().is_empty() {
            self.shared.sink.emit(CoreEventDto::SecretSessionOnly);
        }
        kind
    }

    pub fn secret_clear(&self, profile_id: &str) -> Result<(), UiError> {
        if self.profile(profile_id)?.protocol == ConnectionProtocol::System {
            return Ok(());
        }
        if self.connections.vault.delete(&secret_key(profile_id)) {
            Ok(())
        } else {
            Err(secret_removal_failed())
        }
    }

    /// Connects a profile. `secret` is the password (or key passphrase) typed for this
    /// attempt; without it the stored one is used (keychain or session), else none. The
    /// result is one of the states of `ConnectOutcomeDto`; other failures are errors.
    pub fn connection_connect(
        &self,
        profile_id: &str,
        secret: Option<String>,
        expected: Option<&ConnectionProfileDto>,
    ) -> Result<ConnectOutcomeDto, UiError> {
        let stored = self.profile(profile_id)?;
        // The editor window can change host/user/port while the UI still shows the old target.
        if expected.is_some_and(|shown_to_user| shown(&stored) != *shown_to_user) {
            return Err(profile_changed());
        }
        if stored.protocol == ConnectionProtocol::System {
            let root = self.system_mount_connect(profile_id)?;
            return Ok(ConnectOutcomeDto::Connected {
                connection_id: profile_id.into(),
                root,
                secret_store: SecretStoreDto::None,
            });
        }
        let provided = secret.map(Self::secret_from).transpose()?;
        // A new attempt ends an older open question of this profile.
        lock(&self.connections.pending).remove(profile_id);
        self.connect_with(profile_id, provided, DecisionConfirm::ask(), None, expected)
    }

    /// Answers the trust question of `connection_connect`: only the fingerprint that was
    /// reported is accepted (another one ends the question), then the connect is finished.
    pub fn connection_trust(
        &self,
        profile_id: &str,
        decision: TrustDecisionDto,
        fingerprint: &str,
    ) -> Result<ConnectOutcomeDto, UiError> {
        self.profile(profile_id)?;
        let pending = lock(&self.connections.pending)
            .remove(profile_id)
            .ok_or_else(|| invalid("Es gibt keine offene Rückfrage zu diesem Profil"))?;
        if pending.created.elapsed() > TRUST_QUESTION_TTL {
            return Err(invalid("Die Rückfrage ist abgelaufen; bitte neu verbinden"));
        }
        let given = normalize_fingerprint(fingerprint);
        if given != pending.fingerprint {
            return Err(invalid(
                "Der Fingerabdruck passt nicht zur Rückfrage; bitte neu verbinden",
            ));
        }
        let decision = match decision {
            TrustDecisionDto::Once => TrustDecision::TrustOnce,
            TrustDecisionDto::Always => TrustDecision::TrustAlways,
        };
        self.connect_with(
            profile_id,
            pending.secret,
            DecisionConfirm::decided(decision, given),
            Some((pending.pin_key, pending.generation)),
            Some(&pending.profile),
        )
    }

    fn connect_with(
        &self,
        profile_id: &str,
        provided: Option<Secret>,
        confirm: std::sync::Arc<DecisionConfirm>,
        confirmation: Option<(PinKey, u64)>,
        expected: Option<&ConnectionProfileDto>,
    ) -> Result<ConnectOutcomeDto, UiError> {
        let settings_guard = lock(&self.connections.settings_lock);
        let profile = self.profile(profile_id)?;
        // Checked on the snapshot every later step is verified against.
        if expected.is_some_and(|shown_to_user| shown(&profile) != *shown_to_user) {
            return Err(profile_changed());
        }
        let pin_key = pin_protocol(&profile)
            .filter(|_| profile.transport != SshTransport::Openssh)
            .map(|protocol| {
                PinKey::new(
                    crate::connections::remote_protocol(protocol),
                    &profile.host,
                    profile.port,
                )
            });
        let generation = pin_key
            .as_ref()
            .map(|key| self.connections.pins.generation(key));
        if confirmation.as_ref().is_some_and(|(key, confirmed)| {
            Some(key) != pin_key.as_ref() || Some(*confirmed) != generation
        }) {
            return Err(invalid(
                "Das Vertrauen wurde zurückgesetzt; bitte neu verbinden",
            ));
        }
        drop(settings_guard);
        let pin_lock = pin_key.as_ref().map(|key| {
            lock(&self.connections.pin_locks)
                .entry(key.clone())
                .or_default()
                .clone()
        });
        // Never wait for a server's attempt while holding the global settings lock.
        let _pin_guard = pin_lock.as_ref().map(|mutex| lock(mutex));
        let settings_guard = lock(&self.connections.settings_lock);
        if self.profile(profile_id)? != profile
            || generation
                != pin_key
                    .as_ref()
                    .map(|key| self.connections.pins.generation(key))
        {
            return Err(invalid("Das Verbindungsprofil wurde geändert"));
        }
        if cfg!(not(unix)) && profile.transport == SshTransport::Openssh {
            return Err(UiError::new(
                "opensshMissing",
                "OpenSSH ist auf dieser Plattform nicht verfügbar",
            ));
        }
        let _guard = self.reserve_profile(profile_id, ProfileUse::Connect)?;
        drop(settings_guard);
        self.prune_active();
        let active = lock(&self.connections.active).get(profile_id).cloned();
        let stale = active
            .as_ref()
            .filter(|a| !self.connections.backend.is_live(&a.info.id))
            .map(|a| a.info.id.clone());
        if let Some(id) = stale {
            self.connections.backend.disconnect(&id);
            self.prune_active();
        }
        let secret_kind = self.connections.vault.kind(&secret_key(profile_id), false);
        let settings_guard = lock(&self.connections.settings_lock);
        if self.profile(profile_id)? != profile
            || generation
                != pin_key
                    .as_ref()
                    .map(|key| self.connections.pins.generation(key))
        {
            return Err(invalid("Verbindungsprofil oder Vertrauen wurde geändert"));
        }
        if let Some(active) = lock(&self.connections.active).get(profile_id) {
            return Ok(ConnectOutcomeDto::Connected {
                connection_id: active.info.id.clone(),
                root: vpath_text(&active.info.root),
                secret_store: SecretStoreDto::from(secret_kind),
            });
        }
        profile.validate().map_err(invalid)?;
        self.connections.pins.reload(|| {
            let all = self.load_for_update()?;
            Ok::<_, UiError>(
                all.connections
                    .iter()
                    .flat_map(|p| p.pins.iter().map(pin_to_remote))
                    .collect(),
            )
        })?;
        let pins = self.connections.pins.session();
        let pin_snapshot = pin_key.as_ref().map(|key| {
            (
                self.connections.pins.get(key),
                self.connections.pins.generation(key),
            )
        });
        drop(settings_guard);
        let provided = if profile.transport == SshTransport::Openssh {
            None
        } else {
            provided
        };
        let key = secret_key(profile_id);
        let secret = self.connect_secret(&profile, &key, provided.as_ref())?;
        let result = self.connect_dispatch(&profile, secret, confirm, &pins)?;
        log_connect_result(&profile, &result);
        // Keychain access can prompt too, so it also stays outside settings_lock.
        let kind = self.remember_secret(&profile, &key, provided.as_ref(), &result);
        let _settings_guard = lock(&self.connections.settings_lock);
        let unchanged = self
            .profile(profile_id)
            .is_ok_and(|current| current == profile)
            && pin_snapshot
                == pin_key.as_ref().map(|key| {
                    (
                        self.connections.pins.get(key),
                        self.connections.pins.generation(key),
                    )
                });
        if !unchanged {
            drop(_settings_guard);
            if let Ok(info) = result {
                self.connections.backend.disconnect(&info.id);
            }
            return Err(invalid(
                "Verbindungsprofil oder Vertrauen wurde während des Verbindungsaufbaus geändert",
            ));
        }
        match result {
            Ok(info) => {
                let id = info.id.clone();
                let outcome = self.connected(&profile, info, kind, &pins);
                drop(_settings_guard);
                if outcome.is_err() {
                    self.connections.backend.disconnect(&id);
                }
                outcome
            }
            Err(error) => self.connect_failed(profile_id, &profile, error, provided),
        }
    }

    // Ask before dispatch: an empty passphrase may fail to open a key file
    // without producing an authentication error. An explicitly empty input is valid.
    fn connect_secret(
        &self,
        profile: &ConnectionProfile,
        key: &str,
        provided: Option<&Secret>,
    ) -> Result<Secret, UiError> {
        if let Some(secret) = provided {
            return Ok(secret.clone());
        }
        if profile.save_secret
            && profile.protocol != ConnectionProtocol::Nfs
            && !(profile.protocol == ConnectionProtocol::Smb && profile.guest)
        {
            return self
                .connections
                .vault
                .get(key)
                .ok_or_else(|| UiError::new("needsPassword", "Passwort erforderlich"));
        }
        Ok(Secret::new(""))
    }

    /// Start the transport for the profile's protocol.
    fn connect_dispatch(
        &self,
        profile: &ConnectionProfile,
        secret: Secret,
        confirm: std::sync::Arc<DecisionConfirm>,
        pins: &std::sync::Arc<SessionPins>,
    ) -> Result<Result<ConnectionInfo, ConnectError>, UiError> {
        let confirm: std::sync::Arc<dyn dualfile_remote::trust::ConfirmTrust> = confirm;
        Ok(match profile.protocol {
            ConnectionProtocol::System => {
                return Err(invalid(
                    "System-Einbindung verwendet keinen nativen Transport",
                ))
            }
            ConnectionProtocol::Smb => self.connections.backend.connect_smb(
                dualfile_remote::smb::SmbProfile {
                    name: profile.name.clone(),
                    host: profile.host.clone(),
                    port: profile.port,
                    user: profile.user.clone(),
                    domain: profile.domain.clone(),
                    share: profile.share.clone(),
                    guest: profile.guest,
                    start_folder: profile.start_folder.clone(),
                },
                secret,
            ),
            ConnectionProtocol::Nfs => {
                self.connections
                    .backend
                    .connect_nfs(dualfile_remote::nfs::NfsProfile {
                        name: profile.name.clone(),
                        host: profile.host.clone(),
                        port: profile.port,
                        export: profile.export.clone(),
                        uid: profile.uid,
                        gid: profile.gid,
                        start_folder: profile.start_folder.clone(),
                    })
            }
            ConnectionProtocol::Webdav => self.connections.backend.connect_webdav(
                dualfile_remote::profile::WebdavProfile {
                    name: profile.name.clone(),
                    host: profile.host.clone(),
                    port: profile.port,
                    user: profile.user.clone(),
                    // An empty base path field means the server root.
                    base_path: webdav_base_path(&profile.share),
                    tls: profile.tls != ConnectionTls::None,
                    allow_plaintext: profile.allow_plaintext,
                    start_folder: profile.start_folder.clone(),
                },
                secret,
                confirm,
                pins.clone(),
            ),
            ConnectionProtocol::Sftp => self.connections.backend.connect_sftp(
                sftp_profile(profile),
                secret,
                confirm,
                pins.clone(),
            ),
            _ => self.connections.backend.connect_ftp(
                ftp_profile(profile),
                secret,
                confirm,
                pins.clone(),
            ),
        })
    }

    /// Remember a freshly confirmed secret (or look up where it is kept) after a successful
    /// connect.
    fn remember_secret(
        &self,
        profile: &ConnectionProfile,
        key: &str,
        provided: Option<&Secret>,
        result: &Result<ConnectionInfo, ConnectError>,
    ) -> Option<StoreKind> {
        if result.is_ok() && profile.transport != SshTransport::Openssh {
            match provided {
                Some(secret) if profile.save_secret => Some(self.store_secret(key, secret)),
                _ => self.connections.vault.kind(key, profile.save_secret),
            }
        } else {
            None
        }
    }

    fn connected(
        &self,
        profile: &ConnectionProfile,
        info: ConnectionInfo,
        kind: Option<StoreKind>,
        pins: &SessionPins,
    ) -> Result<ConnectOutcomeDto, UiError> {
        // Fingerprints the user chose to keep go into the profile now. If that cannot be
        // written the connection is closed again: "always" must not silently become "once".
        let added = if profile.transport == SshTransport::Openssh {
            Vec::new()
        } else {
            pins.take_added()
        };
        if !added.is_empty() {
            self.store_pins(&profile.id, &added)?;
        }
        let outcome = ConnectOutcomeDto::Connected {
            connection_id: info.id.clone(),
            root: vpath_text(&info.root),
            secret_store: SecretStoreDto::from(kind),
        };
        lock(&self.connections.active).insert(profile.id.clone(), ActiveConnection { info });
        Ok(outcome)
    }

    /// Caller holds settings_lock. Readers cannot observe the disk/exchange window.
    fn save_profiles_and_pins(&self, current: &Settings) -> Result<(), UiError> {
        self.connections.pins.reload(|| {
            settings::save(&self.config_dir, current, false)?;
            let persisted = self.load_for_update()?;
            Ok(persisted
                .connections
                .iter()
                .flat_map(|p| p.pins.iter().map(pin_to_remote))
                .collect())
        })
    }

    fn store_pins(
        &self,
        profile_id: &str,
        added: &[dualfile_remote::trust::Pin],
    ) -> Result<(), UiError> {
        // Caller holds settings_lock for validation and persistence.
        let mut current = self.load_for_update()?;
        let profile = current
            .connections
            .iter_mut()
            .find(|p| p.id == profile_id)
            .ok_or_else(not_found_profile)?;
        for pin in added {
            let Some(entry) = pin_to_entry(pin) else {
                continue;
            };
            profile.pins.retain(|old| {
                !(old.protocol == entry.protocol
                    && old.host.eq_ignore_ascii_case(&entry.host)
                    && old.port == entry.port)
            });
            profile.pins.push(entry);
        }
        profile.validate().map_err(invalid)?;
        self.save_profiles_and_pins(&current)?;
        Ok(())
    }

    fn connect_failed(
        &self,
        profile_id: &str,
        profile: &ConnectionProfile,
        error: ConnectError,
        provided: Option<Secret>,
    ) -> Result<ConnectOutcomeDto, UiError> {
        match error.trust_error() {
            Some(TrustError::NotConfirmed(request)) => {
                // Remember exactly what the user is shown; only this fingerprint can be
                // confirmed. The typed password waits (in memory) for the answer.
                lock(&self.connections.pending).insert(
                    profile_id.to_owned(),
                    PendingTrust {
                        pin_key: request.key.clone(),
                        generation: self.connections.pins.generation(&request.key),
                        fingerprint: request.sha256.clone(),
                        secret: provided,
                        created: Instant::now(),
                        profile: shown(profile),
                    },
                );
                Ok(ConnectOutcomeDto::NeedsTrust {
                    fingerprint: request.sha256.clone(),
                    key_type: request.key_type.clone(),
                    kind: crate::connections::trust_kind(request),
                    changed: false,
                })
            }
            Some(TrustError::PinMismatch { expected, actual }) => {
                Ok(ConnectOutcomeDto::PinMismatch {
                    old: expected.clone(),
                    new: actual.clone(),
                })
            }
            _ => Err(connect_error(&error)),
        }
    }

    /// App exit: close the connections and drop the secrets held in memory.
    pub(super) fn close_connections(&self) {
        self.connections.backend.disconnect_all();
        lock(&self.connections.active).clear();
        lock(&self.connections.pending).clear();
        self.connections.vault.clear_session();
    }
}

impl AppState {
    pub fn system_places_import(
        &self,
        urls: Vec<String>,
    ) -> Result<Vec<ConnectionEntryDto>, UiError> {
        use dualfile_core::system_places::{discover, DiscoveryPaths};
        let discovered = discover(&DiscoveryPaths::system());
        self.import_discovered_places(discovered, urls)
    }
    pub fn places_save_connection(&self, key: &str) -> Result<(), UiError> {
        let place = crate::places::importable_place(key)?;
        let urls = vec![place.url.clone()];
        self.import_discovered_places(vec![place], urls).map(|_| ())
    }
    fn import_discovered_places(
        &self,
        discovered: Vec<dualfile_core::system_places::SystemPlace>,
        urls: Vec<String>,
    ) -> Result<Vec<ConnectionEntryDto>, UiError> {
        let reserved = lock(&self.connections.settings_lock);
        let mut settings = self.load_for_update()?;
        let before = settings.connections.len();
        settings.connections =
            dualfile_core::system_places::import_places(&settings.connections, &discovered, &urls)
                .map_err(invalid)?;
        if settings.connections[before..]
            .iter()
            .any(|p| reserved.contains(&name_key(&p.name)))
        {
            return Err(invalid("Es gibt schon ein Profil mit diesem Namen"));
        }
        settings::save(&self.config_dir, &settings, false)?;
        drop(reserved);
        self.shared.sink.emit(CoreEventDto::ConnectionsChanged);
        Ok(settings
            .connections
            .iter()
            .map(|p| self.entry_for(p, false))
            .collect())
    }
    pub fn system_mount_connect(&self, id: &str) -> Result<String, UiError> {
        let profile = self.profile(id)?;
        if profile.protocol != ConnectionProtocol::System {
            return Err(invalid("Keine System-Einbindung"));
        }
        let url = profile
            .system_url
            .ok_or_else(|| invalid("System-URL fehlt"))?;
        dualfile_remote::system_mount::connect(
            &url,
            &dualfile_core::system_places::DiscoveryPaths::system(),
        )
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(crate::convert::system_mount_error)
    }
    pub fn system_mount_unmount(&self, id: &str) -> Result<(), UiError> {
        let profile = self.profile(id)?;
        if profile.protocol != ConnectionProtocol::System {
            return Err(invalid("Keine System-Einbindung"));
        }
        crate::places::unmount_profile(
            profile
                .system_url
                .as_deref()
                .ok_or_else(|| invalid("System-URL fehlt"))?,
        )
    }
}

fn log_connect_result(profile: &ConnectionProfile, result: &Result<ConnectionInfo, ConnectError>) {
    match result {
        Ok(_) => log::info!("{}", crate::diagnostics::connection_line(profile, None)),
        // Asking the user to trust a key is a step of the dialog, not a failure.
        Err(error) if error.trust_error().is_some() => {}
        Err(error) => log::error!(
            "{}",
            crate::diagnostics::connection_line(profile, Some(&connect_error(error)))
        ),
    }
}

#[cfg(test)]
mod tests;
