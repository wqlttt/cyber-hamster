//! Provider settings are public to the main webview. Credentials never are.
use crate::messages::{Provider, validate, validate_key};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, MutexGuard},
};
use uuid::Uuid;

type Result<T> = std::result::Result<T, String>;
const STORAGE_ERROR: &str = "无法读写 AI 配置，请检查本地存储。";
const KEYCHAIN_ERROR: &str = "无法访问系统凭据，请检查系统授权，或仅在本次运行中使用密钥。";
const ENTER_KEY: &str = "请填写 API Key。";
const NEW_ENDPOINT: &str = "请求地址已改变，请重新填写 API Key。";
const INVALID_KEY: &str = "API Key 格式无效，请检查后重新填写。";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    #[serde(flatten)]
    pub provider: Provider,
    // Older profiles all have a Keychain entry, but never opt them in to
    // reading it on upgrade. Switching to a session leaves the old item alone.
    #[serde(default = "legacy_keychain")]
    pub has_keychain: bool,
    #[serde(default)]
    pub use_keychain: bool,
    #[serde(skip_deserializing, skip_serializing_if = "std::ops::Not::not")]
    pub needs_key: bool,
}

fn legacy_keychain() -> bool {
    true
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub active: Option<String>,
    pub automatic: bool,
    // v0.2 users enabled sending either a URL or a web article. Their choice did
    // not include captions copied from share messages.
    #[serde(default)]
    pub auto_video: bool,
    #[serde(default)]
    pub organize: bool,
    // Absent on older installs, where opting in covered only the bookmark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub organize_needs_consent: Option<bool>,
    pub profiles: Vec<Profile>,
}

impl Settings {
    fn with_status(mut self, sessions: &SessionKeys) -> Self {
        for p in &mut self.profiles {
            p.needs_key = !p.use_keychain && !sessions.contains_key(&p.id);
        }
        self
    }

    fn index(&self, id: &str) -> Result<usize> {
        self.profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| "该配置已删除，请重新选择。".into())
    }

    fn select(&mut self, id: Option<String>) {
        if self.active != id {
            self.automatic = false;
            self.organize = false;
            self.organize_needs_consent = None;
            self.active = id;
        }
    }

    fn read(db: &Connection) -> Result<Self> {
        let json: String = db
            .query_row("SELECT data FROM settings WHERE id=1", [], |row| row.get(0))
            .map_err(|_| STORAGE_ERROR)?;
        let mut settings: Self = serde_json::from_str(&json).map_err(|_| STORAGE_ERROR)?;
        if settings.organize && settings.organize_needs_consent != Some(false) {
            settings.organize = false;
            settings.organize_needs_consent = Some(true);
        }
        Ok(settings)
    }
}

// The endpoint is also bound to the key inside Keychain. An older database backup
// or an interrupted update must never send a credential to a different URL.
#[derive(Serialize, Deserialize)]
struct Credential {
    endpoint: String,
    key: String,
}

trait Vault: Send + Sync {
    fn read(&self, id: &str) -> Result<Option<Vec<u8>>>;
    fn write(&self, id: &str, bytes: Option<&[u8]>) -> Result<()>;
}

struct Keychain;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use security_framework::passwords::{
        delete_generic_password, get_generic_password, set_generic_password,
    };
    const SERVICE: &str = "app.cyberhamster.desktop.ai";
    // Security.framework errSecItemNotFound. Access-denied errors are not missing items.
    const NOT_FOUND: i32 = -25300;

    impl Vault for Keychain {
        fn read(&self, id: &str) -> Result<Option<Vec<u8>>> {
            match get_generic_password(SERVICE, id) {
                Ok(data) => Ok(Some(data)),
                Err(e) if e.code() == NOT_FOUND => Ok(None),
                Err(_) => Err(KEYCHAIN_ERROR.into()),
            }
        }

        fn write(&self, id: &str, bytes: Option<&[u8]>) -> Result<()> {
            match bytes {
                Some(secret) => {
                    set_generic_password(SERVICE, id, secret).map_err(|_| KEYCHAIN_ERROR.into())
                }
                None => match delete_generic_password(SERVICE, id) {
                    Ok(()) => Ok(()),
                    Err(e) if e.code() == NOT_FOUND => Ok(()),
                    Err(_) => Err(KEYCHAIN_ERROR.into()),
                },
            }
        }
    }
}

#[cfg(windows)]
mod windows;

#[cfg(not(any(windows, target_os = "macos")))]
impl Vault for Keychain {
    fn read(&self, _: &str) -> Result<Option<Vec<u8>>> {
        Err(KEYCHAIN_ERROR.into())
    }
    fn write(&self, _: &str, _: Option<&[u8]>) -> Result<()> {
        Err(KEYCHAIN_ERROR.into())
    }
}

fn supplied(key: Option<&str>) -> Result<Option<&str>> {
    let Some(key) = key.map(str::trim).filter(|k| !k.is_empty()) else {
        return Ok(None);
    };
    validate_key(key)?;
    Ok(Some(key))
}

pub struct Profiles {
    state: Mutex<State>,
    vault: Box<dyn Vault>,
}

type SessionKeys = HashMap<String, Credential>;

struct State {
    db: Connection,
    sessions: SessionKeys,
}

struct KeyChange {
    id: String,
    next: Option<Credential>,
    keychain: bool,
    forget: bool,
}

impl Profiles {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).map_err(|_| STORAGE_ERROR)?;
        Self::new(db, Box::new(Keychain))
    }

    fn new(db: Connection, vault: Box<dyn Vault>) -> Result<Self> {
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS settings(
                id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL
            );",
        )
        .map_err(|_| STORAGE_ERROR)?;
        let initial = serde_json::to_string(&Settings::default()).map_err(|_| STORAGE_ERROR)?;
        db.execute(
            "INSERT OR IGNORE INTO settings(id,data) VALUES(1,?)",
            [initial],
        )
        .map_err(|_| STORAGE_ERROR)?;
        Ok(Self {
            state: Mutex::new(State {
                db,
                sessions: HashMap::new(),
            }),
            vault,
        })
    }

    fn state(&self) -> Result<MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| STORAGE_ERROR.into())
    }

    pub fn list(&self) -> Result<Settings> {
        let state = self.state()?;
        Ok(Settings::read(&state.db)?.with_status(&state.sessions))
    }

    // Serialize all profile changes, including Keychain operations. The SQLite write
    // lock also prevents a second app instance from updating a stale settings snapshot.
    fn change(
        &self,
        apply: impl FnOnce(&mut Settings, &SessionKeys) -> Result<Option<KeyChange>>,
    ) -> Result<Settings> {
        let mut state = self.state()?;
        let State { db, sessions } = &mut *state;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| STORAGE_ERROR)?;
        let mut settings = Settings::read(&tx)?;
        let change = apply(&mut settings, sessions)?;
        let json = serde_json::to_string(&settings).map_err(|_| STORAGE_ERROR)?;
        tx.execute("UPDATE settings SET data=? WHERE id=1", [json])
            .map_err(|_| STORAGE_ERROR)?;

        if let Some(change) = change.as_ref().filter(|c| c.keychain || c.forget) {
            let encoded = change
                .next
                .as_ref()
                .filter(|_| change.keychain)
                .map(serde_json::to_vec)
                .transpose()
                .map_err(|_| INVALID_KEY)?;
            let previous = self.vault.read(&change.id)?;
            self.vault.write(&change.id, encoded.as_deref())?;
            if tx.commit().is_err() {
                self.vault
                    .write(&change.id, previous.as_deref())
                    .map_err(|_| "配置未保存，系统凭据恢复失败，请重新填写 API Key。")?;
                return Err(STORAGE_ERROR.into());
            }
        } else {
            tx.commit().map_err(|_| STORAGE_ERROR)?;
        }
        // Memory-only keys are never serialized, even transiently for rollback.
        if let Some(change) = change {
            if !change.keychain
                && let Some(secret) = change.next
            {
                sessions.insert(change.id, secret);
            } else {
                sessions.remove(&change.id);
            }
        }
        Ok(settings.with_status(sessions))
    }

    fn stored_key(
        &self,
        profile: &Profile,
        endpoint: &str,
        sessions: &SessionKeys,
        use_keychain: bool,
    ) -> Result<String> {
        if validate(&profile.provider)? != endpoint {
            return Err(NEW_ENDPOINT.into());
        }
        let decoded: Credential;
        let saved = if use_keychain {
            if !profile.has_keychain {
                return Err(ENTER_KEY.into());
            }
            let bytes = self.vault.read(&profile.id)?.ok_or(ENTER_KEY)?;
            decoded = serde_json::from_slice(&bytes).map_err(|_| INVALID_KEY)?;
            &decoded
        } else {
            sessions.get(&profile.id).ok_or(ENTER_KEY)?
        };
        if saved.endpoint != endpoint {
            return Err(NEW_ENDPOINT.into());
        }
        supplied(Some(&saved.key))?
            .map(str::to_owned)
            .ok_or_else(|| ENTER_KEY.into())
    }

    // For use only inside Rust, never registered as an IPC command.
    pub fn key_for(
        &self,
        id: Option<&str>,
        provider: &Provider,
        key: Option<&str>,
        use_keychain: bool,
    ) -> Result<String> {
        let endpoint = validate(provider)?;
        if let Some(key) = supplied(key)? {
            return Ok(key.to_owned());
        }
        let id = id.ok_or(ENTER_KEY)?;
        let state = self.state()?;
        let settings = Settings::read(&state.db)?;
        let i = settings.index(id)?;
        self.stored_key(
            &settings.profiles[i],
            &endpoint,
            &state.sessions,
            use_keychain,
        )
    }

    pub fn save(
        &self,
        id: Option<String>,
        provider: Provider,
        key: Option<String>,
        use_keychain: bool,
    ) -> Result<Settings> {
        let endpoint = validate(&provider)?;
        let key = supplied(key.as_deref())?;
        self.change(|s, sessions| {
            let index = id.as_deref().map(|id| s.index(id)).transpose()?;
            let id = id.unwrap_or_else(|| Uuid::new_v4().to_string());
            let previous = index.map(|i| &s.profiles[i]);
            let forget = !use_keychain && previous.is_some_and(|p| p.use_keychain);
            let secret = match key {
                Some(value) => Some(value.to_owned()),
                None => {
                    let old = previous.ok_or(ENTER_KEY)?;
                    let existing = self.stored_key(old, &endpoint, sessions, old.use_keychain)?;
                    (old.use_keychain != use_keychain).then_some(existing)
                }
            };
            let change = secret.map(|key| KeyChange {
                id: id.clone(),
                next: Some(Credential {
                    endpoint: endpoint.clone(),
                    key,
                }),
                keychain: use_keychain,
                forget,
            });
            if let Some(i) = index {
                let previous = &s.profiles[i].provider;
                if s.active.as_ref() == Some(&id)
                    && (validate(previous)? != endpoint
                        || previous.mode != provider.mode
                        || previous.fallback != provider.fallback)
                {
                    s.automatic = false;
                    s.organize = false;
                    s.organize_needs_consent = None;
                }
                s.profiles[i].provider = provider;
                s.profiles[i].use_keychain = use_keychain;
                s.profiles[i].has_keychain =
                    use_keychain || (s.profiles[i].has_keychain && !forget);
            } else {
                if s.profiles.is_empty() {
                    s.select(Some(id.clone()));
                }
                s.profiles.push(Profile {
                    id,
                    provider,
                    use_keychain,
                    has_keychain: use_keychain,
                    needs_key: false,
                });
            }
            Ok(change)
        })
    }

    pub fn activate(&self, id: Option<String>) -> Result<Settings> {
        self.change(|s, _| {
            if let Some(id) = &id {
                s.index(id)?;
            }
            s.select(id);
            Ok(None)
        })
    }

    pub fn set_automatic(&self, value: bool) -> Result<Settings> {
        self.change(|s, _| {
            if value && s.active.is_none() {
                return Err("请先选用一个 AI 配置。".into());
            }
            s.automatic = value;
            s.auto_video = value;
            Ok(None)
        })
    }

    pub fn set_organize(&self, value: bool) -> Result<Settings> {
        self.change(|s, sessions| {
            if value {
                let i = s.index(s.active.as_deref().ok_or("请先启用 AI 服务")?)?;
                let profile = &s.profiles[i];
                if !profile.use_keychain && !sessions.contains_key(&profile.id) {
                    return Err(ENTER_KEY.into());
                }
            }
            s.organize = value;
            s.organize_needs_consent = Some(false);
            Ok(None)
        })
    }

    pub fn delete(&self, id: &str, remove_keychain: bool) -> Result<Settings> {
        self.change(|s, _| {
            let i = s.index(id)?;
            let profile = s.profiles.remove(i);
            if s.active.as_deref() == Some(id) {
                s.select(None);
            }
            Ok(Some(KeyChange {
                id: profile.id,
                next: None,
                keychain: remove_keychain && profile.has_keychain,
                forget: false,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashMap,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
    };

    #[derive(Default)]
    struct FakeVault {
        entries: Mutex<HashMap<String, Vec<u8>>>,
        locked: AtomicBool,
    }
    impl Vault for Arc<FakeVault> {
        fn read(&self, id: &str) -> Result<Option<Vec<u8>>> {
            Ok(self.entries.lock().unwrap().get(id).cloned())
        }
        fn write(&self, id: &str, bytes: Option<&[u8]>) -> Result<()> {
            if self.locked.load(Ordering::Relaxed) {
                return Err(KEYCHAIN_ERROR.into());
            }
            let mut entries = self.entries.lock().unwrap();
            if let Some(bytes) = bytes {
                entries.insert(id.to_owned(), bytes.to_vec());
            } else {
                entries.remove(id);
            }
            Ok(())
        }
    }

    fn fixture() -> (Profiles, Arc<FakeVault>, Provider) {
        let vault = Arc::new(FakeVault::default());
        let profiles = Profiles::new(
            Connection::open_in_memory().unwrap(),
            Box::new(vault.clone()),
        )
        .unwrap();
        let p = Provider {
            name: "个人".into(),
            base_url: "https://gateway.example".into(),
            path: "/v1/messages".into(),
            model: "claude-opus-5-5".into(),
            auth: "api_key".into(),
            mode: "text".into(),
            stream: false,
            fallback: false,
            prompt: String::new(),
        };
        (profiles, vault, p)
    }

    #[test]
    fn older_auto_organization_cannot_share_category_names_without_a_new_opt_in() {
        let (db, _, profile) = fixture();
        let mut saved = db.save(None, profile, Some("key".into()), true).unwrap();
        saved.organize = true;
        saved.automatic = true;
        let legacy = serde_json::to_value(saved).unwrap();
        assert!(legacy.get("organize_needs_consent").is_none());
        db.state()
            .unwrap()
            .db
            .execute(
                "UPDATE settings SET data=? WHERE id=1",
                [legacy.to_string()],
            )
            .unwrap();
        let migrated = db.list().unwrap();
        assert!(migrated.automatic);
        assert!(!migrated.organize);
        assert_eq!(migrated.organize_needs_consent, Some(true));
        db.set_automatic(false).unwrap();
        assert!(!db.list().unwrap().organize);
        db.set_organize(true).unwrap();
        assert!(db.list().unwrap().organize);
        assert_eq!(db.list().unwrap().organize_needs_consent, Some(false));
        db.set_organize(false).unwrap();
        assert!(!db.list().unwrap().organize);
    }

    #[test]
    fn older_profiles_keep_their_consent_and_stream_is_per_service() {
        let (db, _, mut p) = fixture();
        p.mode = "web_fetch".into();
        let mut old = serde_json::to_value(&p).unwrap();
        old.as_object_mut().unwrap().remove("stream");
        old.as_object_mut().unwrap().remove("fallback");
        let mut upgraded: Provider = serde_json::from_value(old).unwrap();
        assert!(!upgraded.stream && !upgraded.fallback);
        assert_eq!(upgraded.mode, "web_fetch");
        let first = db
            .save(None, upgraded.clone(), Some("test-value".into()), false)
            .unwrap()
            .active
            .unwrap();
        db.set_automatic(true).unwrap();
        upgraded.stream = true;
        db.save(Some(first.clone()), upgraded.clone(), None, false)
            .unwrap();
        db.save(None, p, Some("another-test-value".into()), false)
            .unwrap();
        let saved = db.list().unwrap();
        assert!(saved.profiles[0].provider.stream && !saved.profiles[1].provider.stream);
        assert!(saved.automatic);
        upgraded.mode = "smart".into();
        assert!(
            !db.save(Some(first), upgraded, None, false)
                .unwrap()
                .automatic
        );
    }

    #[test]
    fn only_first_save_activates_and_switches_stop_automatic_sending() {
        let (db, vault, p) = fixture();
        assert_eq!(db.list().unwrap(), Settings::default());
        assert!(db.set_automatic(true).is_err());
        let a = db
            .save(None, p.clone(), Some("private1".into()), true)
            .unwrap()
            .active
            .unwrap();
        db.set_automatic(true).unwrap();
        let settings = db
            .save(
                None,
                Provider {
                    name: "备用".into(),
                    ..p.clone()
                },
                Some("private2".into()),
                true,
            )
            .unwrap();
        let b = settings.profiles[1].id.clone();
        assert!(settings.automatic && settings.active.as_ref() == Some(&a));
        assert!(!db.activate(Some(b.clone())).unwrap().automatic);
        assert_eq!(db.key_for(Some(&a), &p, None, true).unwrap(), "private1");
        assert_eq!(db.key_for(Some(&b), &p, None, true).unwrap(), "private2");
        assert!(db.activate(Some("bad-id".into())).is_err());
        assert!(db.activate(None).unwrap().active.is_none());
        assert!(
            db.save(None, p.clone(), Some("private3".into()), true)
                .unwrap()
                .active
                .is_none()
        );
        db.activate(Some(a.clone())).unwrap();
        db.set_automatic(true).unwrap();
        assert!(db.delete(&b, true).unwrap().automatic);
        let settings = db.delete(&a, true).unwrap();
        assert!(settings.active.is_none() && !settings.automatic);
        assert!(!vault.entries.lock().unwrap().contains_key(&a));
        assert!(db.key_for(Some(&a), &p, None, true).is_err());
        assert!(db.save(Some(a), p, Some("new".into()), true).is_err());
    }

    #[test]
    fn credentials_bound_to_endpoint_and_never_serialized_to_database_or_ui() {
        let (db, _, mut p) = fixture();
        assert!(db.save(None, p.clone(), None, true).is_err());
        assert!(
            db.save(None, p.clone(), Some("injected\r\nheader".into()), true)
                .is_err()
        );
        let initial = db
            .save(None, p.clone(), Some("test-only-secret".into()), true)
            .unwrap();
        let id = initial.active.clone().unwrap();
        let raw: String = db
            .state()
            .unwrap()
            .db
            .query_row("SELECT data FROM settings", [], |r| r.get(0))
            .unwrap();
        assert!(!raw.contains("test-only-secret"));
        assert!(
            !serde_json::to_string(&initial)
                .unwrap()
                .contains("test-only-secret")
        );
        db.set_automatic(true).unwrap();
        p.base_url.push_str("/v1/");
        assert!(
            db.save(Some(id.clone()), p.clone(), Some("  ".into()), true)
                .unwrap()
                .automatic
        );
        p.mode = "web_fetch".into();
        assert!(
            !db.save(Some(id.clone()), p.clone(), None, true)
                .unwrap()
                .automatic
        );
        db.set_automatic(true).unwrap();
        p.fallback = true;
        assert!(
            !db.save(Some(id.clone()), p.clone(), None, true)
                .unwrap()
                .automatic
        );
        db.set_automatic(true).unwrap();
        p.path = "/v1/custom".into();
        assert_eq!(
            db.key_for(Some(&id), &p, None, true).unwrap_err(),
            NEW_ENDPOINT
        );
        assert!(db.save(Some(id.clone()), p.clone(), None, true).is_err());
        p.base_url = "https://another.example".into();
        assert!(db.key_for(Some(&id), &p, None, true).is_err());
        assert_eq!(
            db.key_for(Some(&id), &p, Some("oneshot"), true).unwrap(),
            "oneshot"
        );
        assert!(
            !db.save(Some(id.clone()), p.clone(), Some("rotated".into()), true)
                .unwrap()
                .automatic
        );
        assert_eq!(db.key_for(Some(&id), &p, None, true).unwrap(), "rotated");
        db.state()
            .unwrap()
            .db
            .execute("UPDATE settings SET data=?", [raw])
            .unwrap();
        assert_eq!(
            db.key_for(Some(&id), &initial.profiles[0].provider, None, true)
                .unwrap_err(),
            NEW_ENDPOINT
        );
    }

    #[test]
    fn direct_key_stays_in_session_memory_without_vault_access() {
        let (db, vault, p) = fixture();
        let saved = db
            .save(None, p.clone(), Some("session-only".into()), false)
            .unwrap();
        let id = saved.active.clone().unwrap();
        assert!(vault.entries.lock().unwrap().is_empty());
        assert!(!saved.profiles[0].needs_key);
        assert_eq!(
            db.key_for(Some(&id), &p, None, false).unwrap(),
            "session-only"
        );
        let raw: String = db
            .state()
            .unwrap()
            .db
            .query_row("SELECT data FROM settings", [], |r| r.get(0))
            .unwrap();
        assert!(!raw.contains("session-only"));
    }

    #[test]
    fn database_commit_failure_restores_existing_key() {
        let (db, _, p) = fixture();
        let previous = db
            .save(None, p.clone(), Some("before".into()), true)
            .unwrap();
        let id = previous.active.clone().unwrap();
        // Fail at COMMIT, after the vault mutation has already succeeded.
        db.state()
            .unwrap()
            .db
            .execute_batch(
                "PRAGMA foreign_keys=ON;
             CREATE TABLE check_commit(
                fake_id INTEGER REFERENCES settings(id) DEFERRABLE INITIALLY DEFERRED
             );
             CREATE TRIGGER fail_commit AFTER UPDATE ON settings BEGIN
                INSERT INTO check_commit(fake_id) VALUES(999);
             END;",
            )
            .unwrap();
        assert!(
            db.save(Some(id.clone()), p.clone(), Some("after".into()), true)
                .is_err()
        );
        assert_eq!(db.key_for(Some(&id), &p, None, true).unwrap(), "before");
        assert!(db.delete(&id, true).is_err());
        assert_eq!(db.key_for(Some(&id), &p, None, true).unwrap(), "before");
        assert_eq!(db.list().unwrap(), previous);
    }

    #[test]
    fn switching_storage_moves_the_current_key_and_forgets_the_saved_copy() {
        let (db, vault, mut p) = fixture();
        let id = db
            .save(None, p.clone(), Some("test-session".into()), false)
            .unwrap()
            .active
            .unwrap();
        db.set_organize(true).unwrap();
        let persistent = db.save(Some(id.clone()), p.clone(), None, true).unwrap();
        assert!(persistent.profiles[0].use_keychain && persistent.organize);
        assert!(!db.state().unwrap().sessions.contains_key(&id));
        assert_eq!(
            db.key_for(Some(&id), &p, None, true).unwrap(),
            "test-session"
        );
        vault.locked.store(true, Ordering::Relaxed);
        assert!(db.save(Some(id.clone()), p.clone(), None, false).is_err());
        assert!(db.list().unwrap().profiles[0].use_keychain);
        vault.locked.store(false, Ordering::Relaxed);
        let memory = db.save(Some(id.clone()), p.clone(), None, false).unwrap();
        assert!(!memory.profiles[0].has_keychain && !memory.profiles[0].needs_key);
        assert!(vault.entries.lock().unwrap().is_empty());
        assert_eq!(
            db.key_for(Some(&id), &p, None, false).unwrap(),
            "test-session"
        );
        p.path = "/new".into();
        assert!(db.save(Some(id.clone()), p.clone(), None, true).is_err());
        assert!(
            !db.save(Some(id), p, Some("different".into()), false)
                .unwrap()
                .organize
        );
    }

    #[test]
    fn failed_keychain_write_rolls_back_changes_and_deletions() {
        let (db, vault, p) = fixture();
        let previous = db
            .save(None, p.clone(), Some("first".into()), true)
            .unwrap();
        let id = previous.active.clone().unwrap();
        vault.locked.store(true, Ordering::Relaxed);
        let renamed = Provider {
            name: "renamed".into(),
            ..p.clone()
        };
        assert!(
            db.save(Some(id.clone()), renamed, Some("second".into()), true)
                .is_err()
        );
        assert!(db.delete(&id, true).is_err());
        assert_eq!(db.list().unwrap(), previous);
        assert_eq!(db.key_for(Some(&id), &p, None, true).unwrap(), "first");
    }
}
