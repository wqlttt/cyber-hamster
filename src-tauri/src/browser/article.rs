//! One pending, user-initiated handoff. No tab polling, background rendering,
//! native access to model credentials, or persistent copy of a Chrome excerpt.
use super::{Bridge, chrome, registration};
use crate::{
    main_only,
    store::{Library, Result},
};
use serde::{Deserialize, Serialize};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{Manager, State, WebviewWindow};

const EXPIRED: &str = "读取请求已过期或网页不匹配，请在仓鼠中重新发起。";
const TTL: Duration = Duration::from_secs(300);

struct Pending {
    id: i64,
    url: String,
    ticket: String,
    until: Instant,
}

#[derive(Default)]
pub(super) struct Requests(Mutex<Option<Pending>>);

#[derive(Serialize, Clone)]
pub(super) struct Delivery {
    pub id: i64,
    pub ticket: String,
    pub text: String,
}

impl Requests {
    fn begin(&self, db: &Library, id: i64) -> Result<String> {
        let item = db.get(id)?;
        let url = item.data.url;
        if !db.preferences()?.online || item.data.video.is_some() || item.summarizing {
            return Err("请确认已开启联网解析，且当前网页未在总结中。".into());
        }
        if url::Url::parse(&url).is_ok_and(|u| u.path().to_ascii_lowercase().ends_with(".pdf")) {
            return Err("Chrome 内置 PDF 阅读器暂不支持提取正文。".into());
        }
        let ticket = uuid::Uuid::new_v4().to_string();
        *self.0.lock().map_err(|_| EXPIRED)? = Some(Pending {
            id,
            url,
            ticket: ticket.clone(),
            until: Instant::now() + TTL,
        });
        Ok(ticket)
    }

    pub(super) fn ticket(&self, id: i64, url: &str) -> Option<String> {
        self.0
            .lock()
            .ok()?
            .as_ref()
            .filter(|p| p.id == id && p.url == url && p.until > Instant::now())
            .map(|p| p.ticket.clone())
    }

    pub(super) fn cancel(&self, ticket: Option<&str>) {
        if let Ok(mut pending) = self.0.lock()
            && pending
                .as_ref()
                .is_some_and(|p| ticket.is_none_or(|t| p.ticket == t))
        {
            *pending = None;
        }
    }

    pub(super) fn receive(
        &self,
        db: &Library,
        url: &str,
        ticket: String,
        text: String,
    ) -> Result<Delivery> {
        let mut pending = self.0.lock().map_err(|_| EXPIRED)?;
        let p = pending
            .as_ref()
            .filter(|p| p.ticket == ticket && p.url == url && p.until > Instant::now())
            .ok_or(EXPIRED)?;
        if !db.preferences()?.online || db.get(p.id)?.data.url != url {
            return Err(EXPIRED.into());
        }
        if text.len() > 48_000
            || !(100..=12_000).contains(&text.trim().chars().count())
            || text.chars().count() > 12_000
            || text.contains('\0')
        {
            return Err("没有收到可用的网页正文。".into());
        }
        let id = p.id;
        *pending = None;
        Ok(Delivery { id, ticket, text })
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
pub enum Action {
    Begin { id: i64 },
    Open { ticket: String },
    Cancel { ticket: String },
}

#[tauri::command]
pub fn chrome_article(
    window: WebviewWindow,
    bridge: State<Bridge>,
    db: State<Library>,
    action: Action,
) -> Result<Option<String>> {
    main_only(&window)?;
    let requests = &bridge.articles;
    match action {
        Action::Begin { id } => {
            let exe = std::env::current_exe().map_err(|_| "找不到当前应用")?;
            if !registration::registered(&bridge.dir, &exe, false) {
                return Err("请先在「设置 → 浏览器插件」中连接 Chrome。".into());
            }
            bridge.listen(window.app_handle())?;
            requests.begin(&db, id).map(Some)
        }
        Action::Open { ticket } => {
            let (id, url) = requests
                .0
                .lock()
                .map_err(|_| EXPIRED)?
                .as_ref()
                .filter(|p| p.ticket == ticket && p.until > Instant::now())
                .map(|p| (p.id, p.url.clone()))
                .ok_or(EXPIRED)?;
            if !db.preferences()?.online || db.get(id)?.data.url != url {
                return Err(EXPIRED.into());
            }
            chrome::open_bookmark(&url)?;
            Ok(None)
        }
        Action::Cancel { ticket } => {
            requests.cancel(Some(&ticket));
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::{Change, handle};
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn one_matching_desktop_request_only_yields_a_preview() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let url = "https://example.org/my-study";
        let (saved, _) = db.browser_save(url.into(), "论文".into()).unwrap();
        let requests = Requests::default();
        let lookup = |url: &str| {
            handle(
                &db,
                &requests,
                json!({"type":"lookup","url":url}).to_string().as_bytes(),
                "test",
                |_| panic!(),
            )
            .unwrap()
        };
        let article = |url: &str, ticket: &str, text: String| {
            let mut event = None;
            let request = json!({"type":"article","ticket":ticket,"url":url,"text":text});
            let result = handle(
                &db,
                &requests,
                request.to_string().as_bytes(),
                "test",
                |e| event = Some(e),
            );
            (result, event)
        };
        assert!(lookup(url).get("article_ticket").is_none());
        let ticket = requests.begin(&db, saved.id).unwrap();
        assert!(
            lookup("https://example.org/other")
                .get("article_ticket")
                .is_none()
        );
        assert_eq!(lookup(url)["article_ticket"], ticket);
        let body = "用户阅读的原文".repeat(80);
        assert!(article(url, "unknown", body.clone()).0.is_err());
        assert!(
            article("https://example.org/other", &ticket, body.clone())
                .0
                .is_err()
        );
        assert!(article(url, &ticket, "a".repeat(12_001)).0.is_err());
        assert!(article(url, &ticket, "太短".into()).0.is_err());
        let (result, Some(Change::Article(delivery))) = article(url, &ticket, body.clone()) else {
            panic!()
        };
        assert_eq!(result.unwrap(), json!({"ok":true}));
        assert_eq!(delivery.text, body);
        assert!(article(url, &ticket, body.clone()).0.is_err());
        assert!(lookup(url).get("article_ticket").is_none());
        let item = db.get(saved.id).unwrap();
        assert!(!item.summarizing && item.summary.is_none() && item.note.is_empty());
        let t = requests.begin(&db, saved.id).unwrap();
        requests.cancel(Some(&ticket));
        assert_eq!(requests.ticket(saved.id, url), Some(t.clone()));
        requests.cancel(Some(&t));
        assert!(article(url, &t, body.clone()).0.is_err());
        let t = requests.begin(&db, saved.id).unwrap();
        requests.0.lock().unwrap().as_mut().unwrap().until = Instant::now();
        assert!(article(url, &t, body).0.is_err());
    }
}
