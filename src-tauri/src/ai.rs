//! AI runs only after a manual command or a confirmed new bookmark with explicit opt-in.
//! Keep the exact selected profile for a job so queued work cannot follow a switch.
use crate::{
    main_only,
    messages::{self, LocalPage, Provider, Summary, SummaryResult},
    notify,
    profiles::{Profile, Profiles, Settings},
    store::{Bookmark, Library, Result, Task},
};
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::Semaphore;

static SLOTS: Semaphore = Semaphore::const_new(2);

// The macOS Keychain may wait on an access dialog. Never block the event loop.
async fn with_profiles<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&Profiles) -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<Profiles>()))
        .await
        .map_err(|_| "无法访问 AI 配置")?
}

#[tauri::command]
pub async fn ai_settings(app: AppHandle, window: WebviewWindow) -> Result<Settings> {
    main_only(&window)?;
    with_profiles(app, Profiles::list).await
}

fn cancel(app: &AppHandle, automatic_only: bool) -> Result<()> {
    for id in app.state::<Library>().cancel_ai(automatic_only)? {
        notify(app, id);
    }
    Ok(())
}

#[tauri::command]
pub async fn ai_save(
    app: AppHandle,
    window: WebviewWindow,
    id: Option<String>,
    provider: Provider,
    key: Option<String>,
    use_keychain: Option<bool>,
) -> Result<Settings> {
    main_only(&window)?;
    let changed = id.clone();
    let settings = with_profiles(app.clone(), move |p| {
        p.save(id, provider, key, use_keychain.unwrap_or(false))
    })
    .await?;
    if changed.is_some() && changed == settings.active {
        cancel(&app, false)?;
    }
    Ok(settings)
}

#[tauri::command]
pub async fn ai_activate(
    app: AppHandle,
    window: WebviewWindow,
    id: Option<String>,
) -> Result<Settings> {
    main_only(&window)?;
    let settings = with_profiles(app.clone(), move |p| p.activate(id)).await?;
    cancel(&app, false)?;
    Ok(settings)
}

#[tauri::command]
pub async fn ai_delete(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    remove_keychain: Option<bool>,
) -> Result<Settings> {
    main_only(&window)?;
    let (settings, active) = with_profiles(app.clone(), move |p| {
        let active = p.list()?.active.as_ref() == Some(&id);
        Ok((p.delete(&id, remove_keychain.unwrap_or(false))?, active))
    })
    .await?;
    if active {
        cancel(&app, false)?;
    }
    Ok(settings)
}

#[tauri::command]
pub async fn ai_automatic(app: AppHandle, window: WebviewWindow, value: bool) -> Result<Settings> {
    main_only(&window)?;
    if value && !app.state::<Library>().preferences()?.online {
        return Err("请先在通用设置中开启联网解析".into());
    }
    let settings = with_profiles(app.clone(), move |p| p.set_automatic(value)).await?;
    if !value {
        cancel(&app, true)?;
    }
    Ok(settings)
}

#[tauri::command]
pub async fn ai_test(
    app: AppHandle,
    window: WebviewWindow,
    id: Option<String>,
    provider: Provider,
    key: Option<String>,
    use_keychain: Option<bool>,
    probe: Option<messages::probe::Probe>,
) -> Result<Option<messages::probe::Report>> {
    main_only(&window)?;
    messages::validate(&provider)?;
    let (key, provider) = with_profiles(app, move |p| {
        let secret = p.key_for(
            id.as_deref(),
            &provider,
            key.as_deref(),
            use_keychain.unwrap_or(false),
        )?;
        Ok((secret, provider))
    })
    .await?;
    if let Some(probe) = probe {
        return messages::probe::run(&provider, &key, probe).await.map(Some);
    }
    messages::test(&provider, &key).await?;
    Ok(None)
}

#[derive(Clone)]
pub struct Job {
    profile: Profile,
    automatic: bool,
    allow_video: bool,
    text_once: bool,
    refresh: bool,
}
impl Job {
    pub fn needs_text(&self) -> bool {
        self.text_once || self.profile.provider.mode == "text"
    }

    pub fn prepare_text(&self) -> bool {
        self.needs_text() || self.profile.provider.mode == "smart" || self.profile.provider.fallback
    }

    fn permitted(&self, settings: &Settings) -> bool {
        settings.active.as_deref() == Some(&self.profile.id)
            && (!self.automatic || settings.automatic)
            && settings.profiles.contains(&self.profile)
    }
}

fn selected(settings: Settings, automatic: bool) -> Option<Job> {
    if automatic && !settings.automatic {
        return None;
    }
    let id = settings.active?;
    let profile = settings
        .profiles
        .into_iter()
        .find(|profile| profile.id == id && !profile.needs_key)?;
    Some(Job {
        profile,
        automatic,
        allow_video: !automatic || settings.auto_video,
        text_once: false,
        refresh: false,
    })
}

// Called only on a new insert. Re-parsing metadata or opening a collection never
// sends existing bookmarks to a model.
pub fn new_bookmark(app: &AppHandle, item: &Bookmark, page: &Task) -> Option<(Job, Task)> {
    let job = selected(app.state::<Profiles>().list().ok()?, true)?;
    if item.data.video.is_some() && !job.allow_video {
        return None;
    }
    let task = app
        .state::<Library>()
        .begin_summary(item.id, Some(page))
        .ok()?;
    Some((job, task))
}

// Only the trusted desktop preview can authorize sending a Chrome excerpt.
// Native messaging can deliver a preview, never start a model request.
#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum ReadOption {
    Refresh,
    Chrome { url: String, text: String },
}

impl Job {
    fn manual_input(
        &mut self,
        item: &Bookmark,
        input: Option<ReadOption>,
    ) -> Result<Option<LocalPage>> {
        if input.is_some() && item.data.video.is_some() {
            return Err("视频请使用文案总结".into());
        }
        match input {
            Some(ReadOption::Refresh) => {
                self.refresh = true;
                self.text_once = true;
                Ok(None)
            }
            Some(ReadOption::Chrome { url, text }) => {
                if item.data.url != url || text.trim().is_empty() || text.chars().count() > 12_000 {
                    return Err("网页或正文已变化，请重新读取".into());
                }
                self.text_once = true;
                Ok(Some(LocalPage {
                    body: Some(text),
                    source: Some("chrome"),
                    ..Default::default()
                }))
            }
            None => Ok(None),
        }
    }
}

#[tauri::command]
pub async fn summarize_link(
    app: AppHandle,
    window: WebviewWindow,
    id: i64,
    profile_id: String,
    text_once: Option<bool>,
    input: Option<ReadOption>,
    wait: Option<bool>,
) -> Result<()> {
    main_only(&window)?;
    let settings = with_profiles(app.clone(), Profiles::list).await?;
    let mut job = selected(settings, false)
        .filter(|j| j.profile.id == profile_id)
        .ok_or("当前配置已变更，请重新选择 AI 服务")?;
    job.text_once = text_once.unwrap_or(false);
    let db = app.state::<Library>();
    if !db.preferences()?.online {
        return Err("请先开启联网解析".into());
    }
    let item = db.get(id)?;
    let extracted = job.manual_input(&item, input)?;
    let task = db.begin_summary(id, None)?;
    notify(&app, id);
    if wait.unwrap_or(false) {
        return summarize(app, item.data.url, job, task, extracted).await;
    }
    enqueue(app, item.data.url, job, task, extracted);
    Ok(())
}

fn check(app: &AppHandle, task: &Task, job: &Job) -> Result<()> {
    let id = task.id;
    let db = app.state::<Library>();
    if task.cancelled()
        || !db.preferences()?.online
        || db.get(id).is_err()
        || !job.permitted(&app.state::<Profiles>().list()?)
    {
        return Err("配置或联网状态已改变，总结已取消".into());
    }
    Ok(())
}

// Share the single metadata read between the bookmark and an automatic summary.
// Cache only bounded, extracted text when explicitly enabled.
pub async fn read_page(url: &str) -> (Option<hamster_extract::Metadata>, LocalPage) {
    match hamster_extract::enrich_with_text(url).await {
        Ok((meta, body)) => {
            let intro = meta.public_intro();
            (
                Some(meta),
                LocalPage {
                    body,
                    intro,
                    ..Default::default()
                },
            )
        }
        Err(message) => (
            None,
            LocalPage {
                issue: Some(message),
                ..Default::default()
            },
        ),
    }
}

// Resolve input lazily: a link-only model must not trigger a local download.
// Pre-supplied text includes automatic summaries and approved Chrome previews.
// Neither is a second opportunity to populate a cache the user just cleared.
async fn summary_page(
    db: &Library,
    task: &Task,
    url: &str,
    extracted: Option<LocalPage>,
    refresh: bool,
    read: impl Future<Output = LocalPage>,
) -> LocalPage {
    if let Some(page) = extracted {
        return page;
    }
    if task.cache_epoch.is_some()
        && !refresh
        && let Some(body) = db.cached_text(task, url)
    {
        return LocalPage {
            body: Some(body),
            source: Some("cache"),
            ..Default::default()
        };
    }
    let page = read.await;
    if task.cache_epoch.is_some()
        && let Some(body) = page.body.as_deref()
    {
        db.cache_text(task, url, body);
    }
    page
}

async fn run(
    app: &AppHandle,
    task: &Task,
    url: &str,
    job: &Job,
    extracted: Option<LocalPage>,
) -> SummaryResult {
    let id = task.id;
    let _slot = SLOTS.acquire().await.map_err(|_| "总结任务已取消")?;
    check(app, task, job)?;
    let video = app.state::<Library>().get(id)?.data.video;
    let caption = if let Some(video) = video {
        if !job.allow_video {
            return Err("请在详情中主动总结视频文案".into());
        }
        Some(
            video
                .caption
                .filter(|text| !text.trim().is_empty())
                .ok_or("缺少视频文案，请粘贴完整分享内容或在编辑中补充。")?,
        )
    } else {
        None
    };
    let profile = job.profile.clone();
    let key = with_profiles(app.clone(), move |p| {
        p.key_for(
            Some(&profile.id),
            &profile.provider,
            None,
            profile.use_keychain,
        )
    })
    .await?;
    if let Some(caption) = caption {
        check(app, task, job)?;
        let text = messages::summarize_video(&job.profile.provider, &key, &caption).await?;
        return Ok(Summary {
            text,
            source: "video",
        });
    }
    let mut provider = job.profile.provider.clone();
    if job.text_once {
        provider.mode = "text".into();
    }
    let db = app.state::<Library>();
    messages::summarize_page(
        &provider,
        &key,
        url,
        || check(app, task, job),
        summary_page(&db, task, url, extracted, job.refresh, async {
            read_page(url).await.1
        }),
    )
    .await
}

pub fn enqueue(app: AppHandle, url: String, job: Job, task: Task, extracted: Option<LocalPage>) {
    tauri::async_runtime::spawn(summarize(app, url, job, task, extracted));
}

async fn summarize(
    app: AppHandle,
    url: String,
    job: Job,
    task: Task,
    extracted: Option<LocalPage>,
) -> Result<()> {
    let result = task
        .run(run(&app, &task, &url, &job, extracted))
        .await
        .ok_or("总结已取消")?;
    let db = app.state::<Library>();
    let write = db.finish_summary(&task, &job.profile.provider.model, result);
    notify(&app, task.id);
    write?;
    if let Some(message) = db.get(task.id)?.summary_error {
        return Err(message);
    }
    Ok(())
}

#[tauri::command]
pub async fn ai_organize_auto(
    app: AppHandle,
    window: WebviewWindow,
    value: bool,
) -> Result<Settings> {
    main_only(&window)?;
    if value && !app.state::<Library>().preferences()?.online {
        return Err("请先在通用设置中开启联网解析".into());
    }
    let settings = with_profiles(app.clone(), move |p| p.set_organize(value)).await?;
    if !value {
        for id in app.state::<Library>().cancel_organize()? {
            notify(&app, id);
        }
    }
    Ok(settings)
}

// Register before loading metadata so that edits, deletion, or revoking consent
// also cancel automatic organization that is still waiting for the page.
pub fn new_organization(app: &AppHandle, id: i64, page: &Task) -> Option<(Job, Task)> {
    let settings = app.state::<Profiles>().list().ok()?;
    if !settings.organize {
        return None;
    }
    let job = selected(settings, false)?;
    let task = app
        .state::<Library>()
        .begin_organize(id, Some(page), true)
        .ok()?;
    Some((job, task))
}

#[tauri::command]
pub async fn organize_link(
    app: AppHandle,
    window: WebviewWindow,
    id: i64,
    profile_id: String,
    apply: bool,
) -> Result<messages::organize::Suggestion> {
    main_only(&window)?;
    let settings = with_profiles(app.clone(), Profiles::list).await?;
    let job = selected(settings, false)
        .filter(|j| j.profile.id == profile_id)
        .ok_or("当前配置已变更，请重新选择 AI 服务")?;
    let task = app.state::<Library>().begin_organize(id, None, apply)?;
    notify(&app, id);
    organize(app, job, task, apply, false).await
}

pub async fn organize(
    app: AppHandle,
    job: Job,
    task: Task,
    apply: bool,
    automatic: bool,
) -> Result<messages::organize::Suggestion> {
    let db = app.state::<Library>();
    let result = task
        .run(async {
            let _slot = SLOTS.acquire().await.map_err(|_| "整理任务已取消")?;
            let profile = job.profile.clone();
            let key = with_profiles(app.clone(), move |p| {
                p.key_for(
                    Some(&profile.id),
                    &profile.provider,
                    None,
                    profile.use_keychain,
                )
            })
            .await?;
            let settings = app.state::<Profiles>().list()?;
            if !job.permitted(&settings)
                || (automatic && !settings.organize)
                || !db.preferences()?.online
                || task.cancelled()
            {
                return Err("配置或联网状态已改变，整理已取消".into());
            }
            let item = db.get(task.id)?;
            let catalog = db.category_catalog()?;
            if task.cancelled() {
                return Err("分类已改变，请重新整理".into());
            }
            messages::organize::suggest(
                &job.profile.provider,
                &key,
                &item.data,
                &catalog.names,
                &catalog.preferred,
            )
            .await
        })
        .await
        .ok_or("整理已取消")?;
    let written = db.finish_organize(&task, result, apply);
    notify(&app, task.id);
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            profiles: vec![Profile {
                id: "primary".into(),
                use_keychain: false,
                has_keychain: false,
                needs_key: false,
                provider: Provider {
                    name: "个人".into(),
                    base_url: "https://gateway.example".into(),
                    path: "/v1/messages".into(),
                    model: "claude-opus-5-5".into(),
                    auth: "api_key".into(),
                    mode: "web_fetch".into(),
                    stream: false,
                    fallback: false,
                    prompt: String::new(),
                },
            }],
            active: Some("primary".into()),
            automatic: false,
            auto_video: false,
            organize: false,
            organize_needs_consent: None,
        }
    }

    #[tokio::test]
    async fn reuse_avoids_download_and_chrome_never_replaces_the_cache() {
        let db = Library::open(std::path::Path::new(":memory:")).unwrap();
        db.cache_settings(Some(true), false).unwrap();
        let item = db
            .add(
                hamster_extract::identify("https://example.org/paper").unwrap(),
                false,
            )
            .unwrap()
            .item;
        let url = &item.data.url;
        let task = db.begin_summary(item.id, None).unwrap();
        let read = |s: &str| LocalPage {
            body: Some(s.to_string()),
            ..Default::default()
        };
        let body = summary_page(&db, &task, url, None, false, async { read("原版") }).await;
        assert_eq!(body.body.as_deref(), Some("原版"));
        let cached = summary_page(&db, &task, url, None, false, async {
            panic!("cache hit must skip HTTP")
        })
        .await;
        assert_eq!(cached.source, Some("cache"));
        let mut job = selected(settings(), false).unwrap();
        let preview = job
            .manual_input(
                &item,
                Some(ReadOption::Chrome {
                    url: url.clone(),
                    text: "临时预览".into(),
                }),
            )
            .unwrap();
        assert!(job.text_once);
        let from_chrome = summary_page(&db, &task, url, preview, false, async {
            panic!("already read")
        })
        .await;
        assert_eq!(from_chrome.source, Some("chrome"));
        assert_eq!(from_chrome.body.as_deref(), Some("临时预览"));
        assert!(
            job.manual_input(
                &item,
                Some(ReadOption::Chrome {
                    url: "https://other.example/".into(),
                    text: "错页".into()
                })
            )
            .is_err()
        );
        let no_article =
            summary_page(&db, &task, url, None, true, async { LocalPage::default() }).await;
        assert!(no_article.body.is_none());
        assert_eq!(db.cached_text(&task, url).as_deref(), Some("原版"));
        summary_page(&db, &task, url, None, true, async { read("新版本") }).await;
        assert_eq!(db.cached_text(&task, url).as_deref(), Some("新版本"));
        let auto = summary_page(&db, &task, url, Some(read("本次解析")), false, async {
            panic!("duplicate HTTP")
        })
        .await;
        assert_eq!(auto.body.as_deref(), Some("本次解析"));
    }

    #[test]
    fn automatic_summaries_require_opt_in_at_both_save_and_dispatch() {
        let mut s = settings();
        assert!(selected(Settings::default(), false).is_none());
        assert!(selected(s.clone(), true).is_none());
        let manual = selected(s.clone(), false).unwrap();
        s.automatic = true;
        let automatic = selected(s.clone(), true).unwrap();
        assert!(!automatic.allow_video);
        assert!(manual.allow_video);
        s.auto_video = true;
        assert!(selected(s.clone(), true).unwrap().allow_video);
        assert!(automatic.permitted(&s));
        s.automatic = false;
        assert!(!automatic.permitted(&s));
        assert!(manual.permitted(&s));
    }

    #[test]
    fn queued_work_cannot_follow_profile_changes() {
        let mut s = settings();
        let job = selected(s.clone(), false).unwrap();
        assert!(!job.needs_text());
        s.active = None;
        assert!(!job.permitted(&s));
        s.active = Some("secondary".into());
        assert!(!job.permitted(&s));
        s.active = Some("primary".into());
        s.profiles[0].provider.mode = "text".into();
        assert!(!job.permitted(&s));
        let text_job = selected(s.clone(), false).unwrap();
        assert!(text_job.needs_text());
        s.profiles[0].provider.base_url = "https://another.example".into();
        assert!(!text_job.permitted(&s));
        s.profiles.clear();
        assert!(selected(s, false).is_none());
    }
}
