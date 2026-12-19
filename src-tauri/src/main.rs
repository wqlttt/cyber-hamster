#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod clipboard;
mod messages;
mod profiles;
mod store;

use base64::{Engine, engine::general_purpose::STANDARD};
use hamster_extract::{Metadata, identify, identify_share};
use image::{ImageReader, Limits};
use std::{io::Cursor, process::Command, sync::Arc};
use store::{Added, Bookmark, Edits, Library, Preferences, Result};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tokio::sync::Semaphore;

fn is_saved(app: &AppHandle, item: &Metadata) -> bool {
    app.state::<Library>().already_saved(item).unwrap_or(false)
}

fn notify(app: &AppHandle) {
    let _ = app.emit_to("main", "library-changed", ());
}

fn thumbnail(bytes: Vec<u8>) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(6000);
    limits.max_image_height = Some(6000);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().ok()?;
    if image.width() < 80 || image.height() < 40 {
        return None;
    }
    let small = image.thumbnail(650, 420).to_rgb8();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 84)
        .encode_image(&small)
        .ok()?;
    Some(jpeg)
}

fn enrich_later(app: AppHandle, id: i64, url: String, job: Option<ai::Job>) {
    // Release the database before any network or CPU work. The clipboard never calls this.
    tauri::async_runtime::spawn(async move {
        let Ok(_permit) = app
            .state::<Arc<Semaphore>>()
            .inner()
            .clone()
            .acquire_owned()
            .await
        else {
            return;
        };
        let db = app.state::<Library>();
        let allowed = || db.preferences().is_ok_and(|p| p.online) && db.get(id).is_ok();
        let (remote, text) = if !allowed() {
            (None, None)
        } else if job.as_ref().is_some_and(ai::Job::needs_text) {
            hamster_extract::enrich_with_text(&url)
                .await
                .map(|(m, body)| (Some(m), body))
                .unwrap_or_default()
        } else {
            (hamster_extract::enrich(&url).await.ok(), None)
        };
        let image = remote.as_ref().and_then(|meta| meta.image.clone());
        if db.finish(id, remote).is_err() {
            return;
        }
        notify(&app);
        // A share may already contain the only usable caption, even on HTTP failure.
        if let Some(job) = job {
            ai::enqueue(app.clone(), id, url, job, text);
        }
        if let Some(src) = image
            && allowed()
            && db.get(id).is_ok_and(|item| !item.custom_cover)
            && let Ok(bytes) = hamster_extract::fetch_image(&src).await
            && let Ok(Some(bytes)) =
                tauri::async_runtime::spawn_blocking(move || thumbnail(bytes)).await
            && db.set_cover(id, &src, bytes).is_ok()
        {
            notify(&app);
        }
    });
}

#[tauri::command]
fn library(db: State<Library>) -> Result<Vec<Bookmark>> {
    db.list()
}

#[tauri::command]
fn preferences(db: State<Library>) -> Result<Preferences> {
    db.preferences()
}

#[tauri::command]
fn configure(app: AppHandle, db: State<Library>, value: Preferences) -> Result<()> {
    db.configure(value)?;
    clipboard::set_enabled(&app, value.monitor);
    Ok(())
}

#[tauri::command]
fn candidate(app: AppHandle) -> Option<Metadata> {
    clipboard::current(&app)
}

#[tauri::command]
fn dismiss(app: AppHandle, url: String) {
    if clipboard::current(&app).is_some_and(|item| item.url == url) {
        clipboard::dismiss(&app);
    }
}

#[tauri::command]
fn inspect_link(url: String, share: Option<String>) -> Result<Metadata> {
    let data = identify(&url)?;
    Ok(share
        .as_deref()
        .and_then(|input| identify_share(input).ok())
        .filter(|post| post.url == data.url)
        .unwrap_or(data))
}

#[tauri::command]
async fn save_link(
    app: AppHandle,
    window: WebviewWindow,
    db: State<'_, Library>,
    url: String,
    share: Option<String>,
) -> Result<Added> {
    let mut data = inspect_link(url, share)?;
    let candidate = clipboard::current(&app).filter(|item| item.url == data.url);
    let active = candidate.is_some();
    if window.label() == "clip" {
        data = candidate.ok_or("剪贴板链接已更换")?;
    }
    let online = db.preferences()?.online;
    let result = db.add(data, online)?;
    if active {
        clipboard::dismiss(&app)
    }
    if result.created && online {
        let job = ai::new_bookmark(&app, &result.item);
        enrich_later(
            app.clone(),
            result.item.id,
            result.item.data.url.clone(),
            job,
        )
    }
    notify(&app);
    Ok(result)
}

#[tauri::command]
fn retry(app: AppHandle, db: State<Library>, id: i64) -> Result<()> {
    if !db.preferences()?.online {
        return Err("请先在设置中打开联网解析".into());
    }
    let url = db.retry(id)?;
    notify(&app);
    enrich_later(app, id, url, None);
    Ok(())
}

#[tauri::command]
fn update(db: State<Library>, id: i64, value: Edits) -> Result<()> {
    db.edit(id, value)
}
#[tauri::command]
fn remove(db: State<Library>, id: i64) -> Result<()> {
    db.remove(id)
}
#[tauri::command]
fn star(db: State<Library>, id: i64, value: bool) -> Result<()> {
    db.set_star(id, value)
}

#[tauri::command]
fn cover(db: State<Library>, id: i64) -> Result<Option<String>> {
    Ok(db
        .cover(id)?
        .map(|bytes| format!("data:image/jpeg;base64,{}", STANDARD.encode(bytes))))
}

#[tauri::command]
async fn attach_cover(
    window: WebviewWindow,
    db: State<'_, Library>,
    id: i64,
    image: String,
) -> Result<()> {
    if window.label() != "main" || db.get(id)?.data.video.is_none() {
        return Err("请在视频收藏详情中选择封面".into());
    }
    const MAX_FILE: usize = 8 * 1024 * 1024;
    if image.len() > MAX_FILE.div_ceil(3) * 4 {
        return Err("请选择不超过 8 MB 的图片".into());
    }
    let jpeg = tauri::async_runtime::spawn_blocking(move || {
        let bytes = STANDARD.decode(image).ok()?;
        (bytes.len() <= MAX_FILE).then_some(())?;
        thumbnail(bytes)
    })
    .await
    .ok()
    .flatten()
    .ok_or("请使用清晰的 PNG、JPEG 或 WebP 图片")?;
    db.attach_cover(id, jpeg)
}

#[tauri::command]
fn copy_link(app: AppHandle, db: State<Library>, id: i64) -> Result<()> {
    clipboard::copy(&app, &db.get(id)?.data.url)
}

#[tauri::command]
fn open_link(db: State<Library>, id: i64) -> Result<()> {
    let url = identify(&db.get(id)?.data.url)?.url;
    let status = Command::new("/usr/bin/open")
        .arg(url)
        .status()
        .map_err(|_| "无法启动浏览器")?;
    if !status.success() {
        return Err("未能打开链接，请检查默认浏览器".into());
    }
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .manage(Arc::new(Semaphore::new(4)))
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            let db = Library::open(&dir.join("library.sqlite3"))?;
            let prefs = db.preferences()?;
            app.manage(db);
            app.manage(profiles::Profiles::open(&dir.join("profiles.sqlite3"))?);
            clipboard::start(app.handle().clone(), prefs.monitor);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                if window.label() == "clip" {
                    clipboard::dismiss(window.app_handle())
                } else {
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            library,
            ai::ai_settings,
            ai::ai_save,
            ai::ai_activate,
            ai::ai_delete,
            ai::ai_test,
            ai::ai_automatic,
            ai::summarize_link,
            preferences,
            configure,
            candidate,
            dismiss,
            inspect_link,
            save_link,
            retry,
            update,
            remove,
            star,
            cover,
            attach_cover,
            copy_link,
            open_link
        ])
        .build(tauri::generate_context!())
        .expect("无法启动赛博仓鼠");
    app.run(|_handle, _event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = _event
            && let Some(main) = _handle.get_webview_window("main")
        {
            let _ = main.show();
            let _ = main.unminimize();
            let _ = main.set_focus();
        }
    });
}
