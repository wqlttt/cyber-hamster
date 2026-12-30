#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod browser;
mod clipboard;
mod desktop;
mod messages;
mod profiles;
mod store;
#[cfg(any(windows, target_os = "macos"))]
mod tray;
mod updates;
#[cfg(windows)]
mod windows;

use base64::{Engine, engine::general_purpose::STANDARD};
use hamster_extract::{Metadata, identify, identify_share};
use image::{ImageReader, Limits};
use std::io::Cursor;
use store::{Added, Bookmark, Edits, Library, Preferences, Result};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tokio::sync::Semaphore;

fn main_only(window: &WebviewWindow) -> Result<()> {
    if window.label() != "main" {
        return Err("请在收藏主窗口中操作".into());
    }
    Ok(())
}

fn is_saved(app: &AppHandle, item: &Metadata) -> bool {
    app.state::<Library>().already_saved(item).unwrap_or(false)
}

fn notify(app: &AppHandle, id: i64) {
    let _ = app.emit_to("main", "library-changed", id);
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

static PAGES: Semaphore = Semaphore::const_new(4);
static COVERS: Semaphore = Semaphore::const_new(3);

fn fetch_cover(app: AppHandle, url: String, task: store::Task) {
    tauri::async_runtime::spawn(async move {
        let cover = task
            .run(async {
                let _permit = COVERS.acquire().await.ok()?;
                let bytes = hamster_extract::fetch_image(&url).await.ok()?;
                tauri::async_runtime::spawn_blocking(move || thumbnail(bytes))
                    .await
                    .ok()?
            })
            .await;
        if let Some(bytes) = cover {
            let _ = app.state::<Library>().set_cover(&task, bytes);
            notify(&app, task.id);
        }
    });
}

fn enrich_later(
    app: AppHandle,
    task: store::Task,
    url: String,
    job: Option<(ai::Job, store::Task)>,
    organization: Option<(ai::Job, store::Task)>,
) {
    tauri::async_runtime::spawn(async move {
        let db = app.state::<Library>();
        let id = task.id;
        let result = task
            .run(async {
                let Ok(_permit) = PAGES.acquire().await else {
                    return (None, None);
                };
                if !db.preferences().is_ok_and(|p| p.online) {
                    return (None, None);
                }
                if task.cache_epoch.is_some()
                    || job
                        .as_ref()
                        .is_some_and(|(job, t)| !t.cancelled() && job.prepare_text())
                {
                    let (meta, page) = ai::read_page(&url).await;
                    if task.cache_epoch.is_some()
                        && meta.as_ref().is_some_and(|m| m.video.is_none())
                        && let Some(body) = page.body.as_deref()
                    {
                        db.cache_text(&task, &url, body);
                    }
                    (meta, Some(page))
                } else {
                    (hamster_extract::enrich(&url).await.ok(), None)
                }
            })
            .await;
        let Some((remote, text)) = result else {
            return;
        };
        let finished = db.finish(&task, remote, job.is_some());
        match finished {
            Ok(cover) => {
                // A share may already contain a usable caption even on HTTP failure.
                if let Some((job, summary)) = job {
                    ai::enqueue(app.clone(), url, job, summary, text);
                }
                if let Some((job, task)) = organization {
                    tauri::async_runtime::spawn(ai::organize(app.clone(), job, task, true, true));
                }
                if let Some((src, cover_task)) = cover {
                    fetch_cover(app.clone(), src, cover_task);
                }
            }
            Err(error) => {
                if let Some((_, task)) = organization {
                    let _ = db.finish_organize(&task, Err(error.clone()), true);
                }
                if let Some((_, summary)) = job {
                    let _ = db.finish_summary(&summary, "", Err(error.into()));
                }
            }
        }
        notify(&app, id);
    });
}

#[tauri::command]
fn changes(db: State<Library>, ids: Vec<i64>) -> Result<Vec<Bookmark>> {
    db.changes(ids)
}

#[tauri::command]
fn library(db: State<Library>) -> Result<Vec<Bookmark>> {
    db.list()
}

#[tauri::command]
async fn article_cache(
    window: WebviewWindow,
    app: AppHandle,
    enabled: Option<bool>,
    clear: Option<bool>,
) -> Result<store::cache::Status> {
    main_only(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Library>()
            .cache_settings(enabled, clear.unwrap_or(false))
    })
    .await
    .map_err(|_| "无法访问正文缓存")?
}

#[tauri::command]
fn preferences(db: State<Library>) -> Result<Preferences> {
    db.preferences()
}

#[tauri::command]
fn configure(app: AppHandle, db: State<Library>, value: Preferences) -> Result<()> {
    for id in db.configure(value)? {
        notify(&app, id);
    }
    if !value.online {
        app.state::<browser::Bridge>().cancel_article();
    }
    clipboard::set_enabled(&app, value.monitor);
    Ok(())
}

#[tauri::command]
fn candidate(app: AppHandle) -> Option<Metadata> {
    let mut data = clipboard::current(&app)?;
    data.category = app
        .state::<Library>()
        .category_catalog()
        .ok()?
        .automatic(&data.category);
    Some(data)
}

#[tauri::command]
fn dismiss(app: AppHandle, url: String) {
    if clipboard::current(&app).is_some_and(|item| item.url == url) {
        clipboard::dismiss(&app);
    }
}

#[tauri::command]
fn inspect_link(db: State<Library>, url: String, share: Option<String>) -> Result<Metadata> {
    let mut data = identify_link(url, share)?;
    data.category = db.category_catalog()?.automatic(&data.category);
    Ok(data)
}

fn identify_link(url: String, share: Option<String>) -> Result<Metadata> {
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
    folder: Option<i64>,
) -> Result<Added> {
    let mut data = identify_link(url, share)?;
    let candidate = clipboard::current(&app).filter(|item| item.url == data.url);
    let active = candidate.is_some();
    if window.label() == "clip" {
        data = candidate.ok_or("剪贴板链接已更换")?;
    }
    let folder = if window.label() == "main" {
        folder
    } else {
        None
    };
    let mut result = db.add_in(data, true, folder)?;
    if active {
        clipboard::dismiss(&app)
    }
    if let Some(task) = result.page.take() {
        let job = ai::new_bookmark(&app, &result.item, &task);
        let organization = ai::new_organization(&app, result.item.id, &task);
        enrich_later(
            app.clone(),
            task,
            result.item.data.url.clone(),
            job,
            organization,
        );
    }
    notify(&app, result.item.id);
    Ok(result)
}

#[tauri::command]
fn retry(app: AppHandle, db: State<Library>, id: i64) -> Result<()> {
    let (url, task) = db.retry(id)?;
    notify(&app, id);
    enrich_later(app, task, url, None, None);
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
    #[cfg(windows)]
    return windows::open(&url);
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "/usr/bin/open"
        } else {
            "xdg-open"
        };
        let status = std::process::Command::new(program)
            .arg(url)
            .status()
            .map_err(|_| "无法启动浏览器")?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| "未能打开链接，请检查默认浏览器".to_owned())
    }
}

#[cfg(any(windows, target_os = "macos"))]
fn show_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

fn main() {
    if browser::native_host() {
        return;
    }
    #[cfg(windows)]
    if windows::activate_existing() {
        return;
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updates::Pending::default())
        .setup(|app| {
            #[cfg(windows)]
            let dir = app.path().app_local_data_dir()?;
            #[cfg(not(windows))]
            let dir = app.path().app_data_dir()?;
            #[cfg(debug_assertions)]
            let dir = dir.join("development");
            std::fs::create_dir_all(&dir)?;
            let db = match Library::open(&dir.join("library.sqlite3")) {
                Ok(db) => db,
                Err(e) if e == store::ALREADY_OPEN => {
                    #[cfg(windows)]
                    windows::activate_existing();
                    app.handle().exit(0);
                    return Ok(());
                }
                Err(e) => return Err(e.into()),
            };
            #[cfg(windows)]
            windows::setup(app)?;
            #[cfg(any(windows, target_os = "macos"))]
            tray::setup(app)?;
            let prefs = db.preferences()?;
            app.manage(db);
            app.manage(profiles::Profiles::open(&dir.join("profiles.sqlite3"))?);
            browser::Bridge::start(app, dir.clone());
            desktop::start(app.handle().clone(), dir.join("backups"));
            clipboard::start(app.handle().clone(), prefs.monitor);
            // Both webviews invoke commands on load. Register their state first,
            // and don't expose a partially initialized window to the user.
            for config in &app.config().app.windows {
                if !config.create {
                    tauri::WebviewWindowBuilder::from_config(app, config)?
                        .visible(false)
                        .build()?;
                }
            }
            if let Some(main) = app.get_webview_window("main") {
                main.show()?;
                let _ = main.set_focus();
            }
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
            browser::browser_connection,
            browser::chrome_setup,
            browser::article::chrome_article,
            article_cache,
            updates::update_info,
            updates::check_update,
            updates::install_update,
            library,
            changes,
            ai::ai_settings,
            ai::ai_save,
            ai::ai_activate,
            ai::ai_delete,
            ai::ai_test,
            ai::ai_automatic,
            ai::summarize_link,
            ai::ai_organize_auto,
            ai::organize_link,
            desktop::categories,
            desktop::change_category,
            desktop::collections,
            desktop::set_collection,
            desktop::drop_collection,
            desktop::batch_edit,
            desktop::trash,
            desktop::restore_deleted,
            desktop::preview_links,
            desktop::save_batch,
            desktop::check_link,
            desktop::list_backups,
            desktop::set_daily,
            desktop::export_backup,
            desktop::preview_backup,
            desktop::apply_backup,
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
    #[cfg(target_os = "macos")]
    {
        // Match LSUIElement before the event loop applies its default launch policy.
        let mut app = app;
        app.set_activation_policy(tauri::ActivationPolicy::Accessory);
        app.run(|handle, event| {
            if let tauri::RunEvent::Reopen { .. } = event {
                show_main(handle)
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    app.run(|_, _| {});
}
