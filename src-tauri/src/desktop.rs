//! Main-window commands for organizing a local library. Backup paths never
//! cross the IPC boundary. A preview token binds confirmation to the exact
//! bytes that we already validated, even if the source file changes.
use crate::{
    PAGES, enrich_later, main_only, notify,
    store::{
        Library, Result,
        archive::{self, Archive, Backups, TrashItem},
        category::Operation,
        group::{Bulk, Collection, LinkDraft, Preview},
    },
};
use serde::Serialize;
use std::{path::PathBuf, sync::Mutex, time::Duration};
use tauri::{AppHandle, Manager, State, WebviewWindow};

struct Storage {
    dir: PathBuf,
    pending: Mutex<Option<(String, Archive)>>,
    error: Mutex<Option<String>>,
}

async fn blocking<T: Send + 'static>(
    app: AppHandle,
    work: impl FnOnce(&Library, &Storage) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || {
        work(&app.state::<Library>(), &app.state::<Storage>())
    })
    .await
    .map_err(|_| "本地操作被中断，请重试")?
}

pub fn start(app: AppHandle, dir: PathBuf) {
    app.manage(Storage {
        dir,
        pending: Mutex::default(),
        error: Mutex::default(),
    });
    tauri::async_runtime::spawn(async move {
        loop {
            let _ = blocking(app.clone(), |db, store| {
                let result = db.daily(&store.dir, None);
                if let Ok(mut error) = store.error.lock() {
                    *error = result.err();
                }
                Ok(())
            })
            .await;
            tokio::time::sleep(Duration::from_secs(3600)).await;
        }
    });
}

#[tauri::command]
pub fn categories(window: WebviewWindow, db: State<Library>) -> Result<Vec<String>> {
    main_only(&window)?;
    Ok(db.category_catalog()?.names)
}

#[tauri::command]
pub async fn change_category(
    app: AppHandle,
    window: WebviewWindow,
    op: Operation,
) -> Result<Vec<String>> {
    main_only(&window)?;
    let (names, cancelled) = blocking(app.clone(), move |db, _| db.change_category(op)).await?;
    for id in cancelled {
        notify(&app, id);
    }
    Ok(names)
}

#[tauri::command]
pub fn collections(window: WebviewWindow, db: State<Library>) -> Result<Vec<Collection>> {
    main_only(&window)?;
    db.collections()
}

#[tauri::command]
pub fn set_collection(
    window: WebviewWindow,
    db: State<Library>,
    id: Option<i64>,
    name: String,
    parent: Option<i64>,
) -> Result<i64> {
    main_only(&window)?;
    db.set_collection(id, name, parent)
}

#[tauri::command]
pub fn drop_collection(window: WebviewWindow, db: State<Library>, id: i64) -> Result<()> {
    main_only(&window)?;
    db.drop_collection(id)
}

#[tauri::command]
pub async fn batch_edit(
    app: AppHandle,
    window: WebviewWindow,
    ids: Vec<i64>,
    operation: Bulk,
) -> Result<()> {
    main_only(&window)?;
    blocking(app, move |db, _| db.bulk(ids, operation)).await
}

#[tauri::command]
pub async fn trash(app: AppHandle, window: WebviewWindow) -> Result<Vec<TrashItem>> {
    main_only(&window)?;
    blocking(app, |db, _| db.trash()).await
}

#[tauri::command]
pub async fn restore_deleted(
    app: AppHandle,
    window: WebviewWindow,
    ids: Vec<i64>,
    purge: bool,
) -> Result<usize> {
    main_only(&window)?;
    blocking(app, move |db, _| db.undo(&ids, purge)).await
}

#[tauri::command]
pub async fn preview_links(
    app: AppHandle,
    window: WebviewWindow,
    drafts: Vec<LinkDraft>,
    html: Option<String>,
) -> Result<Vec<Preview>> {
    main_only(&window)?;
    blocking(app, move |db, _| {
        let input = if let Some(file) = html {
            if file.len() > 8 * 1024 * 1024 {
                return Err("书签文件请控制在 8 MB 内".into());
            }
            hamster_extract::bookmark_links(&file)
                .into_iter()
                .map(|(url, title)| LinkDraft {
                    url,
                    title,
                    note: String::new(),
                })
                .collect()
        } else {
            drafts
        };
        if input.is_empty() {
            return Err("没有找到链接，请检查文本或书签文件".into());
        }
        db.preview_links(input)
    })
    .await
}

#[tauri::command]
pub async fn save_batch(
    app: AppHandle,
    window: WebviewWindow,
    drafts: Vec<LinkDraft>,
    folder: Option<i64>,
    read_pages: bool,
) -> Result<Vec<i64>> {
    main_only(&window)?;
    let rows = blocking(app.clone(), move |db, _| {
        db.add_batch(drafts, folder, read_pages)
    })
    .await?;
    let mut ids = Vec::with_capacity(rows.len());
    for (id, url, task) in rows {
        ids.push(id);
        if let Some(task) = task {
            enrich_later(app.clone(), task, url, None, None);
        }
    }
    Ok(ids)
}

#[tauri::command]
pub async fn check_link(app: AppHandle, window: WebviewWindow, id: i64) -> Result<String> {
    main_only(&window)?;
    let db = app.state::<Library>();
    let (url, task) = db.begin_check(id)?;
    let health = task
        .run(async {
            let Ok(_permit) = PAGES.acquire().await else {
                return "unknown";
            };
            hamster_extract::check_link(&url).await
        })
        .await
        .ok_or("检查已取消")?;
    db.finish_check(&task, health)?;
    notify(&app, id);
    Ok(health.to_owned())
}

#[derive(Serialize)]
pub struct BackupStatus {
    #[serde(flatten)]
    data: Backups,
    error: Option<String>,
}

#[tauri::command]
pub async fn list_backups(app: AppHandle, window: WebviewWindow) -> Result<BackupStatus> {
    main_only(&window)?;
    blocking(app, |db, s| {
        Ok(BackupStatus {
            data: db.backups(&s.dir)?,
            error: s.error.lock().ok().and_then(|e| e.clone()),
        })
    })
    .await
}

#[tauri::command]
pub async fn set_daily(app: AppHandle, window: WebviewWindow, enabled: bool) -> Result<()> {
    main_only(&window)?;
    blocking(app, move |db, s| {
        db.daily(&s.dir, Some(enabled))?;
        if let Ok(mut error) = s.error.lock() {
            *error = None;
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn export_backup(app: AppHandle, window: WebviewWindow, html: bool) -> Result<bool> {
    main_only(&window)?;
    let (title, ext) = if html {
        ("浏览器书签", "html")
    } else {
        ("赛博仓鼠备份", "json")
    };
    let file = rfd::AsyncFileDialog::new()
        .add_filter(title, &[ext])
        .set_file_name(format!("CyberHamster-{}.{ext}", archive::now()))
        .save_file()
        .await;
    let Some(file) = file else {
        return Ok(false);
    };
    blocking(app, move |db, _| db.export_file(file.path(), html)).await?;
    Ok(true)
}

#[derive(Serialize)]
pub struct RestorePreview {
    token: String,
    created: u64,
    links: usize,
    collections: usize,
}

#[tauri::command]
pub async fn preview_backup(
    app: AppHandle,
    window: WebviewWindow,
    name: Option<String>,
) -> Result<Option<RestorePreview>> {
    main_only(&window)?;
    let path = if let Some(name) = name {
        archive::internal_path(&app.state::<Storage>().dir, &name)?
    } else {
        let Some(file) = rfd::AsyncFileDialog::new()
            .add_filter("赛博仓鼠备份", &["json"])
            .pick_file()
            .await
        else {
            return Ok(None);
        };
        file.path().to_owned()
    };
    blocking(app, move |_, s| {
        let doc = Archive::read(&path)?;
        let token = uuid::Uuid::new_v4().to_string();
        let (links, collections) = doc.counts();
        let created = doc.created;
        *s.pending.lock().map_err(|_| "无法预览备份")? = Some((token.clone(), doc));
        Ok(Some(RestorePreview {
            token,
            created,
            links,
            collections,
        }))
    })
    .await
}

#[tauri::command]
pub async fn apply_backup(
    app: AppHandle,
    window: WebviewWindow,
    token: String,
    mode: String,
) -> Result<usize> {
    main_only(&window)?;
    blocking(app, move |db, s| {
        let mut pending = s.pending.lock().map_err(|_| "无法读取备份")?;
        let (_, doc) = pending
            .as_ref()
            .filter(|(id, _)| id == &token)
            .ok_or("请重新选择备份")?;
        let count = match mode.as_str() {
            "merge" | "replace" => db.restore(doc, mode == "replace", &s.dir)?,
            "discard" => 0,
            _ => return Err("请选择还原方式".into()),
        };
        *pending = None;
        Ok(count)
    })
    .await
}
