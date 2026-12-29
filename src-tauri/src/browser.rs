//! Local imports, single-URL operations and requested Chrome text previews. No page fetch, AI,
//! clipboard access or full-library download over native messaging.
pub mod article;
mod channel;
mod chrome;
mod registration;

use crate::{
    main_only,
    store::{Library, Result, extension, group::LinkDraft},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, Manager, State, WebviewWindow, async_runtime};
use tokio::time::timeout;

const HOST: &str = "app.cyberhamster.reading";
const ORIGIN: &str = "chrome-extension://bdiijngckjjifdbobbhmhddpficclkaf/";
const OFFLINE: &str = "请打开仓鼠，并在「设置 → 浏览器插件」中连接当前浏览器。";
const WAIT: Duration = Duration::from_secs(8);

// Only enable the store path in a build that knows the published listing ID.
// The unpacked version keeps its existing identity and browser-local history.
fn store_id() -> Option<&'static str> {
    option_env!("CYBER_HAMSTER_CHROME_STORE_ID")
        .filter(|id| id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)))
}

fn origins(edge: bool) -> Vec<String> {
    let mut allowed = vec![ORIGIN.to_owned()];
    if !edge && let Some(id) = store_id() {
        let origin = format!("chrome-extension://{id}/");
        if origin != ORIGIN {
            allowed.push(origin);
        }
    }
    allowed
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Request {
    Ping {
        version: String,
    },
    Import {
        items: Vec<LinkDraft>,
    },
    Article {
        url: String,
        ticket: String,
        text: String,
    },
    Lookup {
        url: String,
    },
    Save {
        url: String,
        title: String,
    },
    Edit {
        url: String,
        revision: String,
        tags: Vec<String>,
        note: String,
    },
    Undo {
        url: String,
        token: String,
    },
}

enum Change {
    Article(article::Delivery),
    Verified(String),
    Imported(Vec<i64>),
    Bookmark(i64),
}

fn handle(
    db: &Library,
    articles: &article::Requests,
    bytes: &[u8],
    desktop_version: &str,
    notify: impl FnOnce(Change),
) -> Result<Value> {
    let request =
        serde_json::from_slice(bytes).map_err(|_| "浏览器请求格式有误，请检查仓鼠版本。")?;
    match request {
        Request::Ping { version } => {
            if chrome::version(&version).is_none() {
                return Err("插件版本格式有误。".into());
            }
            notify(Change::Verified(version));
            Ok(json!({"ok":true,"version":desktop_version}))
        }
        Request::Import { items } => {
            if !(1..=500).contains(&items.len()) {
                return Err("请选择 1 到 500 条阅读记录".into());
            }
            let created = db.add_batch(items, None, false)?;
            let added = created.len();
            if added != 0 {
                notify(Change::Imported(
                    created.into_iter().map(|(id, _, _)| id).collect(),
                ));
            }
            Ok(json!({"added":added}))
        }
        Request::Lookup { url } => {
            let bookmark = db.browser_lookup(&url)?;
            let mut result = json!({"bookmark":bookmark});
            if let Some(item) = bookmark
                && let Some(ticket) = articles.ticket(item.id, &url)
            {
                result["article_ticket"] = json!(ticket);
            }
            Ok(result)
        }
        Request::Article { url, ticket, text } => {
            notify(Change::Article(articles.receive(db, &url, ticket, text)?));
            Ok(json!({"ok":true}))
        }
        Request::Save { url, title } => {
            let (bookmark, token) = db.browser_save(url, title)?;
            if let Some(token) = token {
                notify(Change::Bookmark(bookmark.id));
                Ok(json!({"bookmark":bookmark,"created":true,"token":token}))
            } else {
                Ok(json!({"bookmark":bookmark,"created":false}))
            }
        }
        Request::Edit {
            url,
            revision,
            tags,
            note,
        } => {
            let bookmark = db.browser_edit(&url, &revision, tags, note)?;
            notify(Change::Bookmark(bookmark.id));
            Ok(json!({"bookmark":bookmark}))
        }
        Request::Undo { url, token } => {
            notify(Change::Bookmark(db.browser_undo(&url, &token)?));
            Ok(json!({"bookmark":null}))
        }
    }
}

fn reply(result: Result<Value>) -> Vec<u8> {
    match result {
        Ok(value) => value,
        Err(error)
            if matches!(
                error.as_str(),
                extension::CONFLICT | extension::UNDO_EXPIRED
            ) =>
        {
            json!({"error":error, "conflict":true})
        }
        Err(error) => json!({"error":error}),
    }
    .to_string()
    .into_bytes()
}

fn relay(dir: &Path, input: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut header = [0; 4];
    input.read_exact(&mut header)?;
    let mut body = vec![0; channel::length(header)?];
    input.read_exact(&mut body)?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            timeout(WAIT, async {
                let mut stream = channel::connect(dir).await?;
                channel::write(&mut stream, &body).await?;
                channel::read(&mut stream).await
            })
            .await?
        })
}

// Handle the native host before Tauri, the Windows singleton or any GUI
// initialization. stdout is exclusively the Chrome/Edge message stream.
pub fn native_host() -> bool {
    let Some(arg) = std::env::args_os().nth(1) else {
        return false;
    };
    let Some(origin) = arg
        .to_str()
        .filter(|s| s.starts_with("chrome-extension://"))
    else {
        return false;
    };
    if origins(false).iter().any(|allowed| allowed == origin) {
        let response = dirs::data_local_dir()
            .map(|dir| dir.join("app.cyberhamster.desktop"))
            .map(|dir| {
                if cfg!(debug_assertions) {
                    dir.join("development")
                } else {
                    dir
                }
            })
            .and_then(|dir| relay(&dir, &mut io::stdin().lock()).ok())
            .unwrap_or_else(|| reply(Err(OFFLINE.into())));
        let mut output = io::stdout().lock();
        let _ = output
            .write_all(&(response.len() as u32).to_ne_bytes())
            .and_then(|_| output.write_all(&response))
            .and_then(|_| output.flush());
    }
    true
}

#[derive(Clone, Copy, Default, Serialize)]
pub struct Connections {
    chrome: bool,
    edge: bool,
}

impl Connections {
    fn read(dir: &Path, exe: &Path) -> Self {
        Self {
            chrome: registration::registered(dir, exe, false),
            edge: registration::registered(dir, exe, true),
        }
    }
}

pub struct Bridge {
    articles: article::Requests,
    dir: PathBuf,
    worker: Mutex<Option<async_runtime::JoinHandle<()>>>,
    verified: Mutex<Option<Verification>>,
}

#[derive(Clone, Serialize)]
struct Verification {
    version: String,
    time: u64,
}

impl Bridge {
    pub fn cancel_article(&self) {
        self.articles.cancel(None);
    }
    pub fn start(app: &mut tauri::App, dir: PathBuf) {
        let bridge = Self {
            articles: article::Requests::default(),
            dir,
            worker: Mutex::new(None),
            verified: Mutex::new(None),
        };
        app.manage(bridge);
        let bridge = app.state::<Bridge>();
        if let Ok(exe) = std::env::current_exe() {
            let connections = Connections::read(&bridge.dir, &exe);
            if (connections.chrome || connections.edge) && bridge.listen(app.handle()).is_err() {
                eprintln!("未能接收浏览器导入，请在设置中重新连接。");
            }
        }
    }

    fn listen(&self, app: &tauri::AppHandle) -> Result<()> {
        let mut worker = self.worker.lock().map_err(|_| OFFLINE)?;
        if worker
            .as_ref()
            .is_some_and(|job| !job.inner().is_finished())
        {
            return Ok(());
        }
        let runtime = async_runtime::handle();
        let _entered = runtime.inner().enter();
        let mut listener =
            channel::Listener::bind(&self.dir).map_err(|_| "无法打开本机浏览器连接")?;
        let app = app.clone();
        let version = app.package_info().version.to_string();
        *worker = Some(async_runtime::spawn(async move {
            while let Ok(mut stream) = listener.accept().await {
                let _ = timeout(WAIT, async {
                    let bytes = channel::read(&mut stream).await?;
                    let result = handle(
                        &app.state::<Library>(),
                        &app.state::<Bridge>().articles,
                        &bytes,
                        &version,
                        |change| match change {
                            Change::Verified(version) => {
                                let bridge = app.state::<Bridge>();
                                if let Ok(mut check) = bridge.verified.lock()
                                    && let Ok(exe) = std::env::current_exe()
                                    && registration::registered(&bridge.dir, &exe, false)
                                {
                                    let receipt = Verification {
                                        version,
                                        time: SystemTime::now()
                                            .duration_since(UNIX_EPOCH)
                                            .unwrap_or_default()
                                            .as_secs(),
                                    };
                                    *check = Some(receipt.clone());
                                    let _ = app.emit_to("main", "chrome-verified", receipt);
                                }
                            }
                            Change::Article(preview) => {
                                let _ = app.emit_to("main", "chrome-article", preview);
                            }
                            Change::Imported(ids) => {
                                let _ = app.emit_to("main", "reading-imported", &ids);
                            }
                            Change::Bookmark(id) => crate::notify(&app, id),
                        },
                    );
                    channel::write(&mut stream, &reply(result)).await
                })
                .await;
            }
        }));
        Ok(())
    }

    fn stop(&self) -> Result<()> {
        if let Some(job) = self.worker.lock().map_err(|_| OFFLINE)?.take() {
            job.abort();
        }
        Ok(())
    }
}

#[tauri::command]
pub fn browser_connection(
    window: WebviewWindow,
    bridge: State<Bridge>,
    browser: Option<String>,
    enabled: Option<bool>,
) -> Result<Connections> {
    main_only(&window)?;
    connection(&window, &bridge, browser.as_deref(), enabled)
}

fn connection(
    window: &WebviewWindow,
    bridge: &Bridge,
    browser: Option<&str>,
    enabled: Option<bool>,
) -> Result<Connections> {
    let exe = std::env::current_exe().map_err(|_| "找不到当前应用")?;
    if let Some(enabled) = enabled {
        let edge = match browser {
            Some("chrome") => false,
            Some("edge") => true,
            _ => return Err("请选择 Chrome 或 Edge".into()),
        };
        if enabled {
            registration::register(&bridge.dir, &exe, edge)?;
        } else {
            registration::unregister(&bridge.dir, edge)?;
            if !edge {
                bridge.articles.cancel(None);
                *bridge.verified.lock().map_err(|_| OFFLINE)? = None;
            }
        }
    }
    let connections = Connections::read(&bridge.dir, &exe);
    if connections.chrome || connections.edge {
        bridge.listen(window.app_handle())?;
    } else {
        bridge.stop()?;
    }
    Ok(connections)
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChromeAction {
    Install,
    Prepare,
    Update,
    Extensions,
    Reveal,
}

#[derive(Serialize)]
pub struct ChromeSetup {
    available: bool,
    registered: bool,
    store: bool,
    package: chrome::Info,
    verified: Option<Verification>,
}

// A status query is read-only. Registration and opening Chrome both require a
// deliberate click in the main desktop window. No arbitrary path or URL input.
#[tauri::command]
pub fn chrome_setup(
    window: WebviewWindow,
    bridge: State<Bridge>,
    action: Option<ChromeAction>,
) -> Result<ChromeSetup> {
    main_only(&window)?;
    let dir = &bridge.dir;
    match action {
        Some(ChromeAction::Install) => {
            let id = store_id().ok_or("Chrome 商店版本尚未开放。")?;
            connection(&window, &bridge, Some("chrome"), Some(true))?;
            chrome::open_chrome(Some(id))?;
        }
        Some(ChromeAction::Prepare | ChromeAction::Update) => {
            let update = matches!(action, Some(ChromeAction::Update));
            chrome::prepare(dir, update)?;
            if update {
                *bridge.verified.lock().map_err(|_| OFFLINE)? = None;
            }
            connection(&window, &bridge, Some("chrome"), Some(true))?;
            chrome::open_chrome(None)?;
            if !update {
                chrome::reveal(dir)?;
            }
        }
        Some(ChromeAction::Extensions) => chrome::open_chrome(None)?,
        Some(ChromeAction::Reveal) => chrome::reveal(dir)?,
        None => {}
    }
    let exe = std::env::current_exe().map_err(|_| "找不到当前应用")?;
    let registered = registration::registered(dir, &exe, false);
    let verified = if registered {
        bridge.verified.lock().map_err(|_| OFFLINE)?.clone()
    } else {
        None
    };
    Ok(ChromeSetup {
        available: chrome::available(),
        registered,
        store: store_id().is_some(),
        package: chrome::info(dir),
        verified,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Edits;

    fn send(db: &Library, request: Value) -> (Value, Option<Change>) {
        let mut event = None;
        let result = handle(
            db,
            &article::Requests::default(),
            request.to_string().as_bytes(),
            "0.6.3-beta.3",
            |change| event = Some(change),
        );
        (serde_json::from_slice(&reply(result)).unwrap(), event)
    }

    #[test]
    fn chrome_handshake_reports_versions_without_accepting_extra_data() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let (reply, event) = send(&db, json!({"type":"ping","version":"0.3.1"}));
        assert_eq!(reply, json!({"ok":true,"version":"0.6.3-beta.3"}));
        assert!(matches!(event, Some(Change::Verified(v)) if v == "0.3.1"));
        for bad in [
            json!({"type":"ping","version":"0.3.1", "url":PAGE}),
            json!({"type":"ping","version":"0..3"}),
            json!({"type":"ping","version":"99999.0"}),
            json!({"type":"ping","version":"<script>"}),
        ] {
            let (reply, event) = send(&db, bad);
            assert!(reply["error"].is_string() && event.is_none());
        }
        assert_eq!(origins(true), vec![ORIGIN.to_string()]);
    }

    const PAGE: &str = "https://example.org/paper.pdf#page=8";

    fn create(db: &Library) -> (Value, i64) {
        let (saved, Some(Change::Bookmark(id))) =
            send(db, json!({"type":"save","url":PAGE,"title":"论文标题"}))
        else {
            panic!()
        };
        assert_eq!(saved["created"], true);
        assert!(saved["token"].is_string());
        assert_eq!(saved["bookmark"]["title"], "论文标题");
        assert_eq!(saved["bookmark"]["url"], PAGE);
        assert_eq!(saved["bookmark"].as_object().unwrap().len(), 5);
        assert!(saved["bookmark"]["revision"].is_string());
        (saved, id)
    }

    #[test]
    fn desktop_and_browser_share_one_explicit_bookmark_without_overwriting() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let lookup = json!({"type":"lookup","url":PAGE});
        assert_eq!(send(&db, lookup.clone()).0, json!({"bookmark":null}));
        let (first, id) = create(&db);
        let before = db.get(id).unwrap();
        assert!(!before.organizing && !before.summarizing);
        assert_eq!(before.status, "local");
        let mut edit = json!({"type":"edit","url":PAGE,"revision":first["bookmark"]["revision"],
                             "tags":["#收藏","论文","论文"],"note":"浏览器批注"});
        db.edit(
            id,
            Edits {
                note: Some("桌面备注".into()),
                ..Default::default()
            },
        )
        .unwrap();
        db.set_star(id, true).unwrap();
        let (conflict, event) = send(&db, edit.clone());
        assert_eq!(conflict["conflict"], true);
        assert!(event.is_none());
        let (duplicate, event) = send(&db, json!({"type":"save","url":PAGE,"title":"不能覆盖"}));
        assert_eq!(duplicate["created"], false);
        assert!(event.is_none() && duplicate.get("token").is_none());
        let current = send(&db, lookup.clone()).0;
        assert_eq!(current["bookmark"], duplicate["bookmark"]);
        assert_eq!(current["bookmark"]["note"], "桌面备注");
        assert_eq!(current["bookmark"]["title"], "论文标题");
        edit["revision"] = current["bookmark"]["revision"].clone();
        let (updated, event) = send(&db, edit.clone());
        assert!(matches!(event, Some(Change::Bookmark(n)) if n == id));
        assert_eq!(updated, send(&db, lookup).0);
        assert_eq!(send(&db, edit).0["conflict"], true);
        let after = db.get(id).unwrap();
        assert_eq!(after.note, "浏览器批注");
        assert_eq!(after.data.tags, ["收藏", "论文"]);
        assert!(after.starred);
        assert_eq!(after.data.category, before.data.category);
        assert_eq!(db.list().unwrap().len(), 1);
    }

    #[test]
    fn undo_only_creates_trash_for_the_exact_unchanged_new_save_once() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let (first, id) = create(&db);
        let undo = json!({"type":"undo","url":PAGE,"token":first["token"]});
        let other = "https://example.org/other";
        let (saved, _) = send(&db, json!({"type":"save","url":other,"title":"其他"}));
        for wrong in [
            json!({"type":"undo","url":other,"token":first["token"]}),
            json!({"type":"undo","url":PAGE,"token":saved["token"]}),
        ] {
            let (reply, event) = send(&db, wrong);
            assert_eq!(reply["conflict"], true);
            assert!(event.is_none());
        }
        let (reply, event) = send(&db, undo.clone());
        assert!(matches!(event, Some(Change::Bookmark(n)) if n == id));
        assert_eq!(reply, json!({"bookmark":null}));
        assert_eq!(db.trash().unwrap().len(), 1);
        assert_eq!(db.undo(&[id], false).unwrap(), 1);
        assert_eq!(send(&db, undo).0["conflict"], true);
        let previous = first["bookmark"]["revision"].as_str().unwrap();
        assert!(
            db.browser_edit(PAGE, previous, vec![], "old".into())
                .is_err()
        );
        assert_eq!(db.list().unwrap().len(), 2);
    }

    #[test]
    fn desktop_change_invalidates_undo_even_if_original_value_is_restored() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let (first, id) = create(&db);
        db.set_star(id, true).unwrap();
        db.set_star(id, false).unwrap();
        let undo = json!({"type":"undo","url":PAGE,"token":first["token"]});
        assert_eq!(send(&db, undo).0["conflict"], true);
        assert!(db.trash().unwrap().is_empty());
    }

    #[test]
    fn rejected_browser_edits_leave_existing_notes_and_revision_intact() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        for invalid in [
            json!({"type":"lookup","url":"file:///private"}),
            json!({"type":"lookup","url":PAGE,"include_all":true}),
            json!({"type":"save","url":"http://127.0.0.1/","title":"x"}),
            json!({"type":"save","url":"https://test:password@example.org/","title":"x"}),
            json!({"type":"save","url":PAGE,"title":"字".repeat(501)}),
        ] {
            let (reply, event) = send(&db, invalid);
            assert!(reply["error"].is_string() && event.is_none());
        }
        let (first, _) = create(&db);
        let rev = first["bookmark"]["revision"].as_str().unwrap();
        for (tags, note) in [
            (vec!["字".repeat(65)], String::new()),
            (vec!["abc".into(); 25], String::new()),
            (vec![], "字".repeat(5001)),
        ] {
            assert!(db.browser_edit(PAGE, rev, tags, note).is_err());
        }
        assert_eq!(
            send(&db, json!({"type":"lookup","url":PAGE})).0["bookmark"],
            first["bookmark"]
        );
    }

    #[test]
    fn imports_selected_links_locally_without_overwriting_notes() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let mut data = json!({"type":"import","items":[{"title":"测试论文","url":PAGE,"note":"阅读时长 3 分钟"}]});
        let (receipt, Some(Change::Imported(ids))) = send(&db, data.clone()) else {
            panic!()
        };
        assert_eq!(receipt, json!({"added":1}));
        assert_eq!(ids.len(), 1);
        data["items"][0]["note"] = json!("不可覆盖用户笔记");
        let (receipt, event) = send(&db, data);
        assert_eq!(receipt, json!({"added":0}));
        assert!(event.is_none());
        let entry = db.get(ids[0]).unwrap();
        assert_eq!(entry.data.url, PAGE);
        assert_eq!(entry.data.title, "测试论文");
        assert_eq!(entry.note, "阅读时长 3 分钟");
        assert_eq!(entry.status, "local");
        assert!(!entry.organizing && !entry.summarizing);
    }

    #[test]
    fn malformed_or_private_input_never_partially_writes() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        for data in [
            json!({"type":"read","items":[]}),
            json!({"type":"import","items":[]}),
            json!({"type":"import","items":[{"url":"https://example.org/"},{"url":"http://localhost/"}]}),
            json!({"type":"import","items":vec![json!({"url":"https://example.org/"});501]}),
        ] {
            let (reply, event) = send(&db, data);
            assert!(reply["error"].is_string() && event.is_none());
        }
        assert!(db.list().unwrap().is_empty());
        assert!(channel::length([0; 4]).is_err());
        assert!(channel::length([255; 4]).is_err());
    }

    #[tokio::test]
    async fn native_message_reaches_the_library_owner_and_returns_a_receipt() {
        let dir = tempfile::tempdir().unwrap();
        let mut listener = channel::Listener::bind(dir.path()).unwrap();
        let root = dir.path().to_owned();
        let client = tokio::task::spawn_blocking(move || {
            let request = json!({"type":"import","items":[{"url":"https://example.org/paper","title":"阅读"}]}).to_string();
            let mut input = (request.len() as u32).to_ne_bytes().to_vec();
            input.extend(request.as_bytes());
            relay(&root, &mut input.as_slice()).unwrap()
        });
        let (mut stream, db) = (
            timeout(WAIT, listener.accept()).await.unwrap().unwrap(),
            Library::open(Path::new(":memory:")).unwrap(),
        );
        let request = channel::read(&mut stream).await.unwrap();
        let result = handle(
            &db,
            &article::Requests::default(),
            &request,
            "0.6.3-beta.3",
            |event| assert!(matches!(event, Change::Imported(_))),
        );
        channel::write(&mut stream, &reply(result)).await.unwrap();
        assert_eq!(client.await.unwrap(), br#"{"added":1}"#);
        assert_eq!(db.list().unwrap()[0].data.title, "阅读");
    }
}
