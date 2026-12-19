//! AI runs only after a manual command or a confirmed new bookmark with explicit opt-in.
//! Keep the exact selected profile for a job so queued work cannot follow a switch.
use crate::{
    messages::{self, Provider},
    notify,
    profiles::{Profile, Profiles, Settings},
    store::{Bookmark, Library, Result},
};
use tauri::{AppHandle, Manager, WebviewWindow};
use tokio::sync::Semaphore;

static SLOTS: Semaphore = Semaphore::const_new(2);

fn main_only(window: &WebviewWindow) -> Result<()> {
    if window.label() != "main" {
        return Err("请在收藏主窗口中操作".into());
    }
    Ok(())
}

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
    with_profiles(app, move |p| {
        p.save(id, provider, key, use_keychain.unwrap_or(false))
    })
    .await
}

#[tauri::command]
pub async fn ai_activate(
    app: AppHandle,
    window: WebviewWindow,
    id: Option<String>,
) -> Result<Settings> {
    main_only(&window)?;
    with_profiles(app, move |p| p.activate(id)).await
}

#[tauri::command]
pub async fn ai_delete(
    app: AppHandle,
    window: WebviewWindow,
    id: String,
    remove_keychain: Option<bool>,
) -> Result<Settings> {
    main_only(&window)?;
    with_profiles(app, move |p| {
        p.delete(&id, remove_keychain.unwrap_or(false))
    })
    .await
}

#[tauri::command]
pub async fn ai_automatic(app: AppHandle, window: WebviewWindow, value: bool) -> Result<Settings> {
    main_only(&window)?;
    if value && !app.state::<Library>().preferences()?.online {
        return Err("请先在通用设置中开启联网解析".into());
    }
    with_profiles(app, move |p| p.set_automatic(value)).await
}

#[tauri::command]
pub async fn ai_test(
    app: AppHandle,
    window: WebviewWindow,
    id: Option<String>,
    provider: Provider,
    key: Option<String>,
    use_keychain: Option<bool>,
) -> Result<()> {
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
    messages::test(&provider, &key).await
}

#[derive(Clone)]
pub struct Job {
    profile: Profile,
    automatic: bool,
    allow_video: bool,
    text_once: bool,
}
impl Job {
    pub fn needs_text(&self) -> bool {
        self.text_once || self.profile.provider.mode == "text"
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
    })
}

// Called only on a new insert. Re-parsing metadata or opening a collection never
// sends existing bookmarks to a model.
pub fn new_bookmark(app: &AppHandle, item: &Bookmark) -> Option<Job> {
    let job = selected(app.state::<Profiles>().list().ok()?, true)?;
    if item.data.video.is_some() && !job.allow_video {
        return None;
    }
    app.state::<Library>().begin_summary(item.id).ok()?;
    Some(job)
}

#[tauri::command]
pub async fn summarize_link(
    app: AppHandle,
    window: WebviewWindow,
    id: i64,
    profile_id: String,
    text_once: Option<bool>,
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
    db.begin_summary(id)?;
    notify(&app);
    enqueue(app, id, item.data.url, job, None);
    Ok(())
}

fn check(app: &AppHandle, id: i64, job: &Job) -> Result<()> {
    let db = app.state::<Library>();
    if !db.preferences()?.online
        || db.get(id).is_err()
        || !job.permitted(&app.state::<Profiles>().list()?)
    {
        return Err("配置或联网状态已改变，总结已取消".into());
    }
    Ok(())
}

async fn run(
    app: &AppHandle,
    id: i64,
    url: &str,
    job: &Job,
    extracted: Option<String>,
) -> Result<String> {
    let _slot = SLOTS.acquire().await.map_err(|_| "总结任务已取消")?;
    check(app, id, job)?;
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
    let body = if caption.is_none() && job.needs_text() {
        // Automatic mode reuses the metadata request, including its failure.
        let text = if job.automatic {
            extracted
        } else {
            hamster_extract::enrich_with_text(url)
                .await
                .ok()
                .and_then(|(_, text)| text)
        };
        Some(text.ok_or("未能提取正文。请检查网页是否可公开阅读，或改用支持读取链接的服务。")?)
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
    check(app, id, job)?;
    if let Some(caption) = caption {
        return messages::summarize_video(&job.profile.provider, &key, &caption).await;
    }
    let mut provider = job.profile.provider.clone();
    if job.text_once {
        provider.mode = "text".into();
    }
    let result = messages::summarize(&provider, &key, url, body.as_deref()).await;
    if provider.mode == "web_fetch"
        && messages::should_fallback_to_text(
            result.as_ref().err().map(String::as_str).unwrap_or(""),
        )
    {
        // A server-side reader can be unavailable, blocked, or return a response
        // shape the gateway does not preserve. Keep the user's URL mode as the
        // first attempt, then use the same model with locally extracted text.
        if let Ok((_, Some(text))) = hamster_extract::enrich_with_text(url).await {
            let mut local = provider;
            local.mode = "text".into();
            return messages::summarize(&local, &key, url, Some(&text)).await;
        }
    }
    result
}

pub fn enqueue(app: AppHandle, id: i64, url: String, job: Job, extracted: Option<String>) {
    tauri::async_runtime::spawn(async move {
        let result = run(&app, id, &url, &job, extracted).await;
        let _ = app
            .state::<Library>()
            .finish_summary(id, &job.profile.provider.model, result);
        notify(&app);
    });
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
                    prompt: String::new(),
                },
            }],
            active: Some("primary".into()),
            automatic: false,
            auto_video: false,
        }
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
