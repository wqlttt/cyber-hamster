pub mod archive;
pub mod bridge;
#[cfg(test)]
#[path = "store/tests.rs"]
mod desktop_tests;
pub mod group;
mod organize;
use crate::messages::{Failure, SummaryResult};
use hamster_extract::Metadata;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use tokio::sync::watch;

pub type Result<T> = std::result::Result<T, String>;

/// Milliseconds since the Unix epoch. Sync cursors and last-write-wins timestamps use this.
pub(crate) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// Clean user-entered tags the same way manual edits do.
pub(crate) fn clean_tags(input: &[String]) -> Result<Vec<String>> {
    let mut tags = Vec::new();
    for raw in input {
        let tag = raw.trim().trim_start_matches('#').trim().to_string();
        if tag.chars().count() > 64 {
            return Err("每个标签最多 64 个字".into());
        }
        if !tag.is_empty() && !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if tags.len() > 24 {
        return Err("每条收藏最多 24 个标签".into());
    }
    Ok(tags)
}

pub struct Library {
    state: Mutex<State>,
    // The lock must outlive the connection. A process crash releases it automatically.
    _lock: Option<File>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Work {
    Page,
    Cover,
    Summary,
    Organize,
    Health,
}

struct Active {
    _cancel: watch::Sender<()>,
    automatic: bool,
}

// Dropping a sender cancels queued and in-flight requests. The receiver also acts as
// a generation check inside the DB lock, so a late response cannot finish a newer job.
pub struct Task {
    pub id: i64,
    kind: Work,
    stop: watch::Receiver<()>,
}

impl Task {
    pub fn cancelled(&self) -> bool {
        self.stop.has_changed().is_err()
    }

    pub async fn run<T>(&self, future: impl Future<Output = T>) -> Option<T> {
        let mut stop = self.stop.clone();
        tokio::select! {
            biased;
            _ = stop.changed() => None,
            value = future => Some(value),
        }
    }
}

struct State {
    db: Connection,
    jobs: HashMap<(i64, Work), Active>,
    // Keep write failures visible and retryable even if SQLite cannot write a status.
    failures: HashMap<(i64, Work), String>,
    covers: HashMap<i64, u64>,
}

impl std::ops::Deref for State {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.db
    }
}

impl State {
    fn cancel(&mut self, mut predicate: impl FnMut(&(i64, Work), &Active) -> bool) -> Vec<i64> {
        let mut ids = Vec::new();
        let mut summaries = Vec::new();
        // Drop every sender before doing any potentially slow disk writes.
        self.jobs.retain(|key, work| {
            if !predicate(key, work) {
                return true;
            }
            ids.push(key.0);
            if key.1 == Work::Summary {
                summaries.push(key.0);
            }
            false
        });
        if !summaries.is_empty() {
            let saved = json(&summaries).and_then(|values| {
                self.db
                    .execute(
                        "UPDATE summaries SET running=0,error='总结已取消',retry_text=0
                 WHERE link_id IN (SELECT value FROM json_each(?))",
                        [values],
                    )
                    .map_err(db_error)
            });
            if let Err(error) = saved {
                for id in summaries {
                    self.failures.insert((id, Work::Summary), error.clone());
                }
            }
        }
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    fn online(&self) -> Result<bool> {
        self.query_row("SELECT online FROM preferences WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(db_error)
    }

    fn start(&mut self, id: i64, kind: Work, automatic: bool) -> Task {
        let (send, stop) = watch::channel(());
        self.failures.remove(&(id, kind));
        self.jobs.insert(
            (id, kind),
            Active {
                _cancel: send,
                automatic,
            },
        );
        Task { id, kind, stop }
    }

    fn overlay(&self, mut b: Bookmark) -> Bookmark {
        if self.jobs.contains_key(&(b.id, Work::Page)) {
            b.status = "pending".into();
        } else if b.status == "pending" {
            b.status = "local".into();
        }
        b.organizing = self.jobs.contains_key(&(b.id, Work::Organize));
        b.organize_error = self.failures.get(&(b.id, Work::Organize)).cloned();
        b.summarizing = self.jobs.contains_key(&(b.id, Work::Summary));
        b.cover_version = self.covers.get(&b.id).copied().unwrap_or_default();
        b.sync_error = [Work::Page, Work::Summary, Work::Cover]
            .iter()
            .find_map(|k| self.failures.get(&(b.id, *k)))
            .cloned();
        b
    }

    fn complete<T>(&mut self, task: &Task, result: Result<T>) -> Result<T> {
        let key = (task.id, task.kind);
        self.jobs.remove(&key);
        if let Err(error) = &result {
            eprintln!("收藏 {} 后台写入失败: {error}", task.id);
            self.failures.insert(key, error.clone());
        }
        result
    }
}
pub const ALREADY_OPEN: &str = "赛博仓鼠已经在运行";
const CUSTOM_CAPTION: i32 = 8;
const CUSTOM_COVER: i32 = 16;

#[derive(Clone, Serialize, Debug)]
pub struct Bookmark {
    pub id: i64,
    pub collection_id: Option<i64>,
    pub health: Option<String>,
    pub checked_at: Option<i64>,
    pub custom_fields: i32,
    pub organizing: bool,
    pub organize_error: Option<String>,
    #[serde(flatten)]
    pub data: Metadata,
    pub starred: bool,
    pub saved: i64,
    pub status: String,
    pub note: String,
    pub has_cover: bool,
    pub cover_version: u64,
    pub sync_error: Option<String>,
    pub custom_cover: bool,
    pub custom_caption: bool,
    /// Last local change in milliseconds since the epoch. Used by the extension bridge.
    pub updated_at: i64,
    pub summary: Option<String>,
    pub summary_model: Option<String>,
    pub summary_source: Option<String>,
    pub summarizing: bool,
    pub summary_error: Option<String>,
    pub summary_can_retry_text: bool,
}

#[derive(Default, Deserialize)]
pub struct Edits {
    pub title: Option<String>,
    pub category: Option<String>,
    pub tags: Option<Vec<String>>,
    pub note: Option<String>,
    pub caption: Option<String>,
}

#[derive(Serialize, Deserialize, Copy, Clone, Debug, PartialEq)]
pub struct Preferences {
    pub monitor: bool,
    pub online: bool,
}

#[derive(Serialize)]
pub struct Added {
    pub item: Bookmark,
    pub created: bool,
    #[serde(skip)]
    pub page: Option<Task>,
}

fn db_error(err: rusqlite::Error) -> String {
    format!("无法读写本地收藏库，请检查磁盘空间或权限。{err}")
}

fn json(value: &impl Serialize) -> Result<String> {
    serde_json::to_string(value).map_err(|_| "无法编码收藏内容".into())
}

fn merge_tags(preferred: &mut Vec<String>, extra: Vec<String>) {
    for tag in extra {
        if preferred.len() < 5 && !preferred.iter().any(|old| old.eq_ignore_ascii_case(&tag)) {
            preferred.push(tag);
        }
    }
}

fn decode(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    let raw: String = row.get(1)?;
    let mut data: Metadata = serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    // Older bookmarks predate the optional video field.
    if data.video.is_none()
        && !data.confirmed_page
        && matches!(
            data.site.as_str(),
            "抖音" | "YouTube" | "哔哩哔哩" | "TikTok"
        )
    {
        data.video = hamster_extract::identify(&data.url)
            .ok()
            .and_then(|m| m.video);
    }
    let edited: i32 = row.get(11)?;
    Ok(Bookmark {
        id: row.get(0)?,
        data,
        collection_id: row.get(14)?,
        health: row.get(15)?,
        checked_at: row.get(16)?,
        custom_fields: edited & 7,
        organizing: false,
        organize_error: None,
        starred: row.get(2)?,
        saved: row.get(3)?,
        status: row.get(4)?,
        note: row.get(5)?,
        has_cover: row.get(6)?,
        cover_version: 0,
        sync_error: None,
        custom_cover: edited & CUSTOM_COVER != 0,
        custom_caption: edited & CUSTOM_CAPTION != 0,
        updated_at: row.get(17)?,
        summary: row.get(7)?,
        summary_model: row.get(8)?,
        summary_source: row.get(13)?,
        summarizing: row.get(9)?,
        summary_error: row.get(10)?,
        summary_can_retry_text: row.get(12)?,
    })
}

const SELECT: &str = "SELECT id,meta,starred,saved,status,note,cover IS NOT NULL,
    s.summary,s.model,coalesce(s.running,0),s.error,edited,coalesce(s.retry_text,0),s.source,collection_id,health,checked_at,updated_at
    FROM links LEFT JOIN summaries AS s ON s.link_id=links.id";

fn find(db: &Connection, id: i64) -> Result<Bookmark> {
    db.query_row(&format!("{SELECT} WHERE id=?"), [id], decode)
        .optional()
        .map_err(db_error)?
        .ok_or_else(|| "这条收藏已删除".into())
}

impl Library {
    pub fn open(path: &Path) -> Result<Self> {
        let lock = if path == Path::new(":memory:") {
            None
        } else {
            let lock = File::options()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(path.with_extension("lock"))
                .map_err(|e| format!("无法打开收藏库锁文件。{e}"))?;
            match lock.try_lock() {
                Ok(()) => Some(lock),
                Err(std::fs::TryLockError::WouldBlock) => return Err(ALREADY_OPEN.into()),
                Err(e) => return Err(format!("无法锁定收藏库。{e}")),
            }
        };
        let db = Connection::open(path).map_err(db_error)?;
        db.busy_timeout(std::time::Duration::from_millis(800))
            .map_err(db_error)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             PRAGMA foreign_keys=ON;
             CREATE TABLE IF NOT EXISTS links(
               id INTEGER PRIMARY KEY AUTOINCREMENT,
               url TEXT NOT NULL UNIQUE, meta TEXT NOT NULL,
               starred INTEGER NOT NULL DEFAULT 0, saved INTEGER NOT NULL DEFAULT (unixepoch()),
               status TEXT NOT NULL, note TEXT NOT NULL DEFAULT '',
               edited INTEGER NOT NULL DEFAULT 0, cover BLOB
             );
             CREATE TABLE IF NOT EXISTS preferences(
               id INTEGER PRIMARY KEY CHECK(id=1),
               monitor INTEGER NOT NULL, online INTEGER NOT NULL
             );
             INSERT OR IGNORE INTO preferences VALUES(1,1,1);
             CREATE TABLE IF NOT EXISTS summaries(
               link_id INTEGER PRIMARY KEY REFERENCES links(id) ON DELETE CASCADE,
               summary TEXT, model TEXT, running INTEGER NOT NULL, error TEXT,
               retry_text INTEGER NOT NULL DEFAULT 0, source TEXT
             );
             UPDATE links SET status='local' WHERE status='pending';",
        )
        .map_err(db_error)?;
        if !db
            .column_exists(None, "summaries", "source")
            .map_err(db_error)?
        {
            db.execute_batch("ALTER TABLE summaries ADD COLUMN source TEXT")
                .map_err(db_error)?;
        }
        group::migrate(&db)?;
        // Local change timestamps for the browser extension bridge. Older rows
        // start from their saved second so the first full sync includes them.
        if !db
            .column_exists(None, "links", "updated_at")
            .map_err(db_error)?
        {
            db.execute_batch(
                "ALTER TABLE links ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
                 UPDATE links SET updated_at = saved * 1000 WHERE updated_at = 0;",
            )
            .map_err(db_error)?;
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS tombstones(
               url TEXT PRIMARY KEY, deleted_at INTEGER NOT NULL
             );
             CREATE TABLE IF NOT EXISTS bridge_meta(
               id INTEGER PRIMARY KEY CHECK(id=1), token TEXT NOT NULL,
               last_seen INTEGER NOT NULL DEFAULT 0, extension_version TEXT
             );",
        )
        .map_err(db_error)?;
        // Older failures have no trustworthy stage. Don't guess it from translated text.
        if !db
            .column_exists(None, "summaries", "retry_text")
            .map_err(db_error)?
        {
            db.execute_batch(
                "ALTER TABLE summaries ADD COLUMN retry_text INTEGER NOT NULL DEFAULT 0",
            )
            .map_err(db_error)?;
        }
        db.execute(
            "UPDATE summaries SET running=0,error='上次总结已中断，请重试',retry_text=0 WHERE running=1",
            [],
        ).map_err(db_error)?;
        Ok(Self {
            state: Mutex::new(State {
                db,
                jobs: HashMap::new(),
                failures: HashMap::new(),
                covers: HashMap::new(),
            }),
            _lock: lock,
        })
    }

    fn db(&self) -> Result<MutexGuard<'_, State>> {
        self.state
            .lock()
            .map_err(|_| "收藏库暂时不可用，请重新启动应用".into())
    }

    pub fn preferences(&self) -> Result<Preferences> {
        self.db()?
            .query_row(
                "SELECT monitor,online FROM preferences WHERE id=1",
                [],
                |r| {
                    Ok(Preferences {
                        monitor: r.get(0)?,
                        online: r.get(1)?,
                    })
                },
            )
            .map_err(db_error)
    }

    pub fn configure(&self, p: Preferences) -> Result<Vec<i64>> {
        let mut db = self.db()?;
        db.execute(
            "UPDATE preferences SET monitor=?,online=? WHERE id=1",
            params![p.monitor, p.online],
        )
        .map_err(db_error)?;
        if !p.online {
            return Ok(db.cancel(|_, _| true));
        }
        Ok(vec![])
    }

    pub fn cancel_organize(&self) -> Result<Vec<i64>> {
        Ok(self
            .db()?
            .cancel(|(_, kind), job| *kind == Work::Organize && job.automatic))
    }

    pub fn cancel_ai(&self, automatic_only: bool) -> Result<Vec<i64>> {
        Ok(self.db()?.cancel(|(_, kind), work| {
            (*kind == Work::Summary && (!automatic_only || work.automatic))
                || (!automatic_only && *kind == Work::Organize)
        }))
    }

    pub fn list(&self) -> Result<Vec<Bookmark>> {
        let db = self.db()?;
        let mut query = db
            .prepare(&format!("{SELECT} ORDER BY id DESC"))
            .map_err(db_error)?;
        query
            .query_map([], |row| decode(row).map(|item| db.overlay(item)))
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)
    }

    pub fn already_saved(&self, incoming: &Metadata) -> Result<bool> {
        let found = self
            .db()?
            .query_row(&format!("{SELECT} WHERE url=?"), [&incoming.url], decode)
            .optional()
            .map_err(db_error)?;
        let Some(item) = found else { return Ok(false) };
        // Let the user confirm a newly available caption on an incomplete bookmark.
        let can_fill = !item.custom_caption
            && incoming
                .video
                .as_ref()
                .is_some_and(|v| v.from_share && v.caption.is_some())
            && item.data.video.is_some_and(|v| v.caption.is_none());
        Ok(!can_fill)
    }

    pub fn get(&self, id: i64) -> Result<Bookmark> {
        let db = self.db()?;
        find(&db, id).map(|b| db.overlay(b))
    }

    pub fn changes(&self, ids: Vec<i64>) -> Result<Vec<Bookmark>> {
        let db = self.db()?;
        let mut query = db
            .prepare_cached(&format!("{SELECT} WHERE id=?"))
            .map_err(db_error)?;
        let mut updates = Vec::new();
        for id in ids {
            if let Some(b) = query.query_row([id], decode).optional().map_err(db_error)? {
                updates.push(db.overlay(b));
            }
        }
        Ok(updates)
    }

    #[cfg(test)]
    pub fn add(&self, data: Metadata, request_page: bool) -> Result<Added> {
        self.add_in(data, request_page, None)
    }

    pub fn add_in(&self, data: Metadata, request_page: bool, folder: Option<i64>) -> Result<Added> {
        let mut db = self.db()?;
        group::check_collection(&db, folder)?;
        let online = request_page && db.online()?;
        let status = "local";
        let created = db
            .execute(
                "INSERT INTO links(url,meta,status,collection_id,updated_at) VALUES(?,?,?,?,?) ON CONFLICT(url) DO NOTHING",
                params![data.url, json(&data)?, status, folder, now_ms()],
            )
            .map_err(db_error)?
            > 0;
        if created {
            db.execute("DELETE FROM tombstones WHERE url=?", [&data.url])
                .map_err(db_error)?;
        }
        let mut item = db
            .query_row(&format!("{SELECT} WHERE url=?"), [data.url], decode)
            .map_err(db_error)?;
        // A later paste of the full share can fill a bookmark saved from a bare URL.
        if !created
            && let Some(share) = data.video.filter(|v| v.from_share)
            && let Some(saved) = item.data.video.as_mut()
        {
            let edited: i32 = db
                .query_row("SELECT edited FROM links WHERE id=?", [item.id], |r| {
                    r.get(0)
                })
                .map_err(db_error)?;
            let mut caption_changed = false;
            saved.author = saved.author.take().or(share.author);
            if saved.caption.is_none() && share.caption.is_some() && !item.custom_caption {
                caption_changed = true;
                saved.caption = share.caption;
                saved.from_share = true;
                if edited & 1 == 0 {
                    item.data.title = data.title;
                }
            }
            if edited & 4 == 0 {
                merge_tags(&mut item.data.tags, data.tags);
            }
            // A saved error for a missing caption no longer applies. Preserve
            // a new automatic job waiting for its first page result.
            let reset = caption_changed
                && !db.jobs.get(&(item.id, Work::Summary)).is_some_and(|job| {
                    job.automatic && db.jobs.contains_key(&(item.id, Work::Page))
                });
            let tx = db.db.transaction().map_err(db_error)?;
            tx.execute(
                "UPDATE links SET meta=?,updated_at=? WHERE id=?",
                params![json(&item.data)?, now_ms(), item.id],
            )
            .map_err(db_error)?;
            if reset {
                tx.execute("DELETE FROM summaries WHERE link_id=?", [item.id])
                    .map_err(db_error)?;
            }
            tx.commit().map_err(db_error)?;
            if caption_changed {
                db.jobs.remove(&(item.id, Work::Organize));
                db.failures.remove(&(item.id, Work::Organize));
            }
            if reset {
                db.jobs.remove(&(item.id, Work::Summary));
                db.failures.remove(&(item.id, Work::Summary));
                item.summary = None;
                item.summary_model = None;
                item.summary_source = None;
                item.summary_error = None;
                item.summary_can_retry_text = false;
            }
        }
        let page = (created && online).then(|| db.start(item.id, Work::Page, false));
        Ok(Added {
            item: db.overlay(item),
            created,
            page,
        })
    }

    pub fn retry(&self, id: i64) -> Result<(String, Task)> {
        let mut db = self.db()?;
        if !db.online()? {
            return Err("请先在设置中打开联网解析".into());
        }
        let item = find(&db, id)?;
        if db.jobs.contains_key(&(id, Work::Page)) {
            return Err("正在解析该链接".into());
        }
        db.jobs.remove(&(id, Work::Cover));
        db.failures.remove(&(id, Work::Cover));
        Ok((item.data.url, db.start(id, Work::Page, false)))
    }

    pub fn begin_summary(&self, id: i64, page: Option<&Task>) -> Result<Task> {
        let mut db = self.db()?;
        let automatic = page.is_some();
        if !db.online()?
            || page.is_some_and(|t| t.id != id || t.kind != Work::Page || t.cancelled())
        {
            return Err("联网已关闭或任务已取消".into());
        }
        find(&db, id)?;
        if db.jobs.contains_key(&(id, Work::Summary)) {
            return Err("正在生成总结，请稍候".into());
        }
        if !automatic && db.jobs.contains_key(&(id, Work::Page)) {
            return Err("请等待网页解析完成".into());
        }
        if let Err(error) = db.execute(
            "INSERT INTO summaries(link_id,running) VALUES(?,1)
             ON CONFLICT(link_id) DO UPDATE SET running=1,error=NULL,retry_text=0",
            [id],
        ) {
            let reason = db_error(error);
            db.failures.insert((id, Work::Summary), reason.clone());
            return Err(reason);
        }
        Ok(db.start(id, Work::Summary, automatic))
    }

    // Only a live task may commit. A failed retry keeps the previous good summary.
    pub fn finish_summary(&self, task: &Task, model: &str, result: SummaryResult) -> Result<()> {
        let mut db = self.db()?;
        if task.cancelled() {
            return Ok(());
        }
        let written = match result {
            Ok(summary) => db.execute(
                "UPDATE summaries SET running=0,summary=?,model=?,source=?,error=NULL,retry_text=0 WHERE link_id=?",
                params![summary.text, model, summary.source, task.id],
            ),
            Err(error) => db.execute(
                "UPDATE summaries SET running=0,retry_text=?,error=? WHERE link_id=?",
                params![matches!(error, Failure::Reader(_)), String::from(error), task.id],
            ),
        }
        .map(|_| ())
        .map_err(db_error);
        db.complete(task, written)
    }

    pub fn finish(
        &self,
        task: &Task,
        remote: Option<Metadata>,
        first: bool,
    ) -> Result<Option<(String, Task)>> {
        let mut db = self.db()?;
        if task.cancelled() {
            return Err("解析已取消".into());
        }
        let id = task.id;
        let initial_auto = first
            && db
                .jobs
                .get(&(id, Work::Summary))
                .is_some_and(|job| job.automatic);
        let written = Self::merge(&mut db.db, id, remote, initial_auto);
        let (changed, cover) = db.complete(task, written)?;
        if !db
            .jobs
            .get(&(id, Work::Organize))
            .is_some_and(|job| job.automatic)
        {
            db.jobs.remove(&(id, Work::Organize));
            db.failures.remove(&(id, Work::Organize));
        }
        if changed {
            db.jobs.remove(&(id, Work::Summary));
            db.failures.remove(&(id, Work::Summary));
        }
        Ok(cover.map(|url| (url, db.start(id, Work::Cover, false))))
    }

    fn merge(
        conn: &mut Connection,
        id: i64,
        remote: Option<Metadata>,
        initial_auto: bool,
    ) -> Result<(bool, Option<String>)> {
        let db = conn.transaction().map_err(db_error)?;
        let saved = find(&db, id)?;
        let current = saved.data;
        let previous = current.video.as_ref().map(|v| v.caption.as_deref());
        let mut changed = false;
        // A short link can land on a generic home page, login screen or app ad.
        let remote = remote.filter(|m| {
            current.video.is_none()
                || m.video.is_some()
                || (m.confirmed_page
                    && hamster_extract::is_ambiguous_short_link(&current.url)
                    && current.video.as_ref().is_some_and(|v| v.caption.is_none())
                    && !saved.custom_cover
                    && !saved.custom_caption)
        });
        let cover = remote
            .as_ref()
            .filter(|_| !saved.custom_cover)
            .and_then(|m| m.image.clone());
        if let Some(mut meta) = remote {
            let edited: i32 = db
                .query_row("SELECT edited FROM links WHERE id=?", [id], |r| r.get(0))
                .map_err(db_error)?;
            if let (Some(saved), Some(page)) = (current.video.as_ref(), meta.video.as_mut()) {
                let keep = edited & CUSTOM_CAPTION != 0
                    || (saved.caption.is_some() && (saved.from_share || page.caption.is_none()));
                if keep {
                    page.caption.clone_from(&saved.caption);
                    page.from_share = saved.from_share;
                    meta.title.clone_from(&current.title);
                }
                page.author = page.author.take().or_else(|| saved.author.clone());
                let mut tags = current.tags.clone();
                merge_tags(&mut tags, meta.tags);
                meta.tags = tags;
                meta.image = meta.image.or(current.image);
            }
            // A slow response must never undo user edits or change the saved destination.
            meta.url = current.url;
            // Keep both custom edits and accepted AI fields across future page reads.
            let edited = edited | (edited >> 5);
            if edited & 1 != 0 {
                meta.title = current.title;
            }
            if edited & 2 != 0 {
                meta.category = current.category;
            }
            if edited & 4 != 0 {
                meta.tags = current.tags;
            }
            // A new bookmark's automatic job has not read its input yet.
            if !initial_auto && previous != meta.video.as_ref().map(|v| v.caption.as_deref()) {
                db.execute("DELETE FROM summaries WHERE link_id=?", [id])
                    .map_err(db_error)?;
                changed = true;
            }
            db.execute(
                "UPDATE links SET meta=?, status='ready',updated_at=? WHERE id=?",
                params![json(&meta)?, now_ms(), id],
            )
            .map_err(db_error)?;
        } else {
            db.execute("UPDATE links SET status='unavailable' WHERE id=?", [id])
                .map_err(db_error)?;
        }
        db.commit().map_err(db_error)?;
        Ok((changed, cover))
    }

    pub fn edit(&self, id: i64, edits: Edits) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.db.transaction().map_err(db_error)?;
        let mask = Self::apply_edit(&tx, id, edits)?;
        tx.commit().map_err(db_error)?;
        Self::invalidate_edit(&mut db, id, mask);
        Ok(())
    }

    fn apply_edit(tx: &Connection, id: i64, edits: Edits) -> Result<i32> {
        let item = find(tx, id)?;
        let mut meta = item.data;
        let mut mask = 0;
        if let Some(title) = edits.title {
            let title = title.trim();
            if title.is_empty() || title.chars().count() > 500 {
                return Err("请填写 1 到 500 个字的标题".into());
            }
            if title != meta.title {
                meta.title = title.into();
                mask |= 1;
            }
        }
        if let Some(category) = edits.category {
            let category = category.trim();
            if category.is_empty() || category.chars().count() > 32 {
                return Err("请填写 1 到 32 个字的分类".into());
            }
            if category != meta.category {
                meta.category = category.into();
                mask |= 2;
            }
        }
        let note = edits.note.unwrap_or(item.note);
        if note.chars().count() > 5000 {
            return Err("笔记最多 5000 字".into());
        }
        if let Some(input) = edits.tags {
            let mut tags = Vec::new();
            for raw in &input {
                let tag = raw.trim().trim_start_matches('#').trim().to_string();
                if tag.chars().count() > 64 {
                    return Err("每个标签最多 64 个字".into());
                }
                if !tag.is_empty() && !tags.contains(&tag) {
                    tags.push(tag);
                }
            }
            if tags.len() > 24 {
                return Err("每条收藏最多 24 个标签".into());
            }
            if tags != meta.tags {
                meta.tags = tags;
                mask |= 4;
            }
        }
        if let (Some(video), Some(input)) = (meta.video.as_mut(), edits.caption) {
            let caption = input.trim();
            if caption.chars().count() > 2000 {
                return Err("视频文案最多 2000 字".into());
            }
            if video.caption.as_deref().unwrap_or("") != caption {
                if video.caption.is_none()
                    && !caption.is_empty()
                    && meta.title == format!("{}视频", meta.site)
                {
                    meta.title = caption.chars().take(140).collect();
                    mask |= 1;
                }
                video.caption = (!caption.is_empty()).then(|| caption.to_owned());
                video.from_share = false;
                mask |= CUSTOM_CAPTION;
                tx.execute("DELETE FROM summaries WHERE link_id=?", [id])
                    .map_err(db_error)?;
            }
        }
        tx.execute(
            "UPDATE links SET meta=?,note=?,edited=(edited|?),updated_at=? WHERE id=?",
            params![json(&meta)?, note.trim(), mask, now_ms(), id],
        )
        .map_err(db_error)?;
        Ok(mask)
    }

    fn invalidate_edit(db: &mut State, id: i64, mask: i32) {
        if mask & (1 | 2 | 4 | CUSTOM_CAPTION) != 0 {
            db.jobs.remove(&(id, Work::Organize));
            db.failures.remove(&(id, Work::Organize));
        }
        if mask & CUSTOM_CAPTION != 0 {
            db.jobs.remove(&(id, Work::Summary));
            db.failures.remove(&(id, Work::Summary));
        }
    }

    pub fn set_star(&self, id: i64, starred: bool) -> Result<()> {
        self.db()?
            .execute(
                "UPDATE links SET starred=?,updated_at=? WHERE id=?",
                params![starred, now_ms(), id],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        let mut db = self.db()?;
        Self::archive_deleted(&mut db, &[id])
    }

    pub fn set_cover(&self, task: &Task, bytes: Option<Vec<u8>>) -> Result<()> {
        let mut db = self.db()?;
        if task.cancelled() {
            return Ok(());
        }
        let id = task.id;
        let written = if let Some(bytes) = bytes {
            db.execute(
                "UPDATE links SET cover=? WHERE id=? AND (edited & ?)=0",
                params![bytes, id, CUSTOM_COVER],
            )
            .map_err(db_error)
        } else {
            Ok(0)
        };
        if db.complete(task, written)? > 0 {
            *db.covers.entry(id).or_default() += 1;
        }
        Ok(())
    }

    pub fn attach_cover(&self, id: i64, bytes: Vec<u8>) -> Result<()> {
        let mut db = self.db()?;
        if find(&db, id)?.data.video.is_none() {
            return Err("请在视频收藏详情中选择封面".into());
        }
        db.execute(
            "UPDATE links SET cover=?,edited=(edited|?) WHERE id=?",
            params![bytes, CUSTOM_COVER, id],
        )
        .map_err(db_error)?;
        db.jobs.remove(&(id, Work::Cover));
        db.failures.remove(&(id, Work::Cover));
        *db.covers.entry(id).or_default() += 1;
        Ok(())
    }

    pub fn cover(&self, id: i64) -> Result<Option<Vec<u8>>> {
        self.db()?
            .query_row("SELECT cover FROM links WHERE id=?", [id], |r| r.get(0))
            .map_err(db_error)
    }
}

#[cfg(test)]
mod tests {
    fn saved_summary(s: &str) -> crate::messages::Summary {
        crate::messages::Summary {
            text: s.into(),
            source: "local",
        }
    }
    use super::*;
    const URL: &str = "https://zh.wikipedia.org/wiki/Wikipedia:%E9%A6%96%E9%A1%B5";

    #[test]
    fn full_share_fills_missing_caption_and_survives_retries_and_manual_cover() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let url = "https://v.douyin.com/iAbcd12/";
        let original = hamster_extract::identify(url).unwrap();
        let added = db.add(original.clone(), true).unwrap();
        let id = added.item.id;
        db.finish(&added.page.unwrap(), None, false).unwrap();
        let share = hamster_extract::identify_share(&format!(
            "6.32 复制打开抖音，看看【小张的作品】如何用电饭煲做蛋糕 #甜点 {url} 03/23 abc:/"
        ))
        .unwrap();
        assert!(!db.already_saved(&share).unwrap());
        let missing = db.begin_summary(id, None).unwrap();
        db.finish_summary(&missing, "model", Err("缺少文案".into()))
            .unwrap();
        let duplicate = db.add(share.clone(), true).unwrap();
        assert!(
            duplicate.item.summary_error.is_none() && db.get(id).unwrap().summary_error.is_none()
        );
        assert!(db.already_saved(&share).unwrap());
        assert!(!duplicate.created);
        assert_eq!(duplicate.item.id, id);
        assert_eq!(duplicate.item.data.title, "如何用电饭煲做蛋糕");
        assert_eq!(
            duplicate.item.data.video.unwrap().author.as_deref(),
            Some("小张")
        );
        assert!(duplicate.item.data.tags.iter().any(|t| t == "甜点"));
        db.finish(
            &db.retry(id).unwrap().1,
            Some(hamster_extract::identify("https://www.douyin.com/").unwrap()),
            false,
        )
        .unwrap();
        assert_eq!(db.get(id).unwrap().status, "unavailable");
        let (_, task) = db.retry(id).unwrap();
        let mut page = original;
        page.image = Some("https://img.example/cover.jpg".to_string());
        let (_, cover) = db
            .finish(&task, Some(page.clone()), false)
            .unwrap()
            .unwrap();
        db.set_cover(&cover, Some(vec![1, 2, 3])).unwrap();
        assert!(db.get(id).unwrap().has_cover);
        assert_eq!(db.get(id).unwrap().data.title, "如何用电饭煲做蛋糕");
        db.attach_cover(id, vec![9]).unwrap();
        let summary = db.begin_summary(id, None).unwrap();
        db.finish_summary(&summary, "model", Ok(saved_summary("蛋糕做法")))
            .unwrap();
        let stale = db.begin_summary(id, None).unwrap();
        db.edit(
            id,
            Edits {
                title: Some("自制蛋糕".into()),
                category: Some("美食".into()),
                tags: Some(vec!["烘焙".into()]),
                note: Some("周末试试".into()),
                caption: Some("六寸蛋糕配方".into()),
            },
        )
        .unwrap();
        assert!(stale.cancelled());
        db.finish_summary(&stale, "model", Ok(saved_summary("旧文案")))
            .unwrap();
        db.add(share, false).unwrap();
        assert!(
            db.finish(&db.retry(id).unwrap().1, Some(page), false)
                .unwrap()
                .is_none()
        );
        db.set_cover(&cover, Some(vec![3])).unwrap();
        let item = db.get(id).unwrap();
        assert!(item.custom_caption && item.custom_cover && item.summary.is_none());
        assert_eq!(item.data.title, "自制蛋糕");
        assert_eq!(item.data.tags, ["烘焙"]);
        assert_eq!(
            item.data.video.unwrap().caption.as_deref(),
            Some("六寸蛋糕配方")
        );
        assert_eq!(db.cover(id).unwrap(), Some(vec![9]));
        assert_eq!(db.list().unwrap().len(), 1);
    }

    #[test]
    fn upgrade_preserves_summaries_and_only_offers_text_after_reader_failure() {
        let path = std::env::temp_dir().join(format!("cyber-hamster-{}.db", uuid::Uuid::new_v4()));
        let db = Library::open(&path).unwrap();
        let id = db
            .add(hamster_extract::identify(URL).unwrap(), false)
            .unwrap()
            .item
            .id;
        let task = db.begin_summary(id, None).unwrap();
        db.finish_summary(&task, "original", Ok(saved_summary("已有摘要")))
            .unwrap();
        // Recreate the v0.3.0 table with a real bookmark and existing summary.
        db.db()
            .unwrap()
            .execute_batch("ALTER TABLE summaries DROP COLUMN retry_text; ALTER TABLE summaries DROP COLUMN source;")
            .unwrap();
        drop(db);
        let db = Library::open(&path).unwrap();
        let migrated = db.get(id).unwrap();
        assert_eq!(migrated.summary.as_deref(), Some("已有摘要"));
        assert!(!migrated.summary_can_retry_text);
        assert_eq!(migrated.summary_source, None);
        let task = db.begin_summary(id, None).unwrap();
        db.finish_summary(&task, "new", Err(Failure::Reader("读取失败".into())))
            .unwrap();
        drop(db);
        let db = Library::open(&path).unwrap();
        let item = db.get(id).unwrap();
        assert!(item.summary_can_retry_text);
        assert_eq!(item.summary.as_deref(), Some("已有摘要"));
        let task = db.begin_summary(id, None).unwrap();
        assert!(!db.get(id).unwrap().summary_can_retry_text);
        db.finish_summary(&task, "new", Err("正文总结失败".into()))
            .unwrap();
        let item = db.get(id).unwrap();
        assert!(!item.summary_can_retry_text);
        assert_eq!(item.summary_model.as_deref(), Some("original"));
        drop(db);
        std::fs::remove_file(path.with_extension("lock")).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn summaries_survive_failed_retries_but_not_deletion() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let id = db
            .add(hamster_extract::identify(URL).unwrap(), false)
            .unwrap()
            .item
            .id;
        let summary = db.begin_summary(id, None).unwrap();
        assert!(db.begin_summary(id, None).is_err());
        assert!(db.list().unwrap()[0].summarizing);
        db.finish_summary(
            &summary,
            "claude-opus-5-5",
            Ok(saved_summary("百科全书首页。")),
        )
        .unwrap();
        let summary = db.begin_summary(id, None).unwrap();
        db.finish_summary(&summary, "other", Err("超时".into()))
            .unwrap();
        let entry = db.get(id).unwrap();
        assert_eq!(entry.summary.as_deref(), Some("百科全书首页。"));
        assert_eq!(entry.summary_model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(entry.summary_source.as_deref(), Some("local"));
        assert!(!entry.summarizing);
        assert_eq!(entry.summary_error.as_deref(), Some("超时"));
        let summary = db.begin_summary(id, None).unwrap();
        db.remove(id).unwrap();
        db.finish_summary(&summary, "other", Ok(saved_summary("已经删掉")))
            .unwrap();
        assert_eq!(
            db.db()
                .unwrap()
                .query_row("SELECT count(*) FROM summaries", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }

    #[test]
    fn save_deduplicate_reopen_and_delete() {
        let path = std::env::temp_dir().join(format!("cyber-hamster-{}.db", std::process::id()));
        let data = hamster_extract::identify(URL).unwrap();
        let db = Library::open(&path).unwrap();
        let item = db.add(data.clone(), true).unwrap();
        assert!(item.created);
        let id = item.item.id;
        let summary = db.begin_summary(id, item.page.as_ref()).unwrap();
        assert!(matches!(Library::open(&path),Err(e) if e==ALREADY_OPEN));
        assert!(!summary.cancelled() && db.get(id).unwrap().summarizing);
        db.set_star(id, true).unwrap();
        let again = db.add(data.clone(), false).unwrap();
        assert!(!again.created && again.item.starred);
        let prefs = Preferences {
            monitor: false,
            online: false,
        };
        db.configure(prefs).unwrap();
        drop(db);
        let db = Library::open(&path).unwrap();
        assert_eq!(db.get(id).unwrap().status, "local");
        assert!(!db.get(id).unwrap().summarizing);
        assert!(db.get(id).unwrap().summary_error.is_some());
        assert_eq!(db.preferences().unwrap(), prefs);
        assert_eq!(db.list().unwrap().len(), 1);
        assert!(
            db.already_saved(&hamster_extract::identify(URL).unwrap())
                .unwrap()
        );
        db.remove(id).unwrap();
        let replacement = db.add(data.clone(), false).unwrap().item;
        assert_ne!(id, replacement.id);
        assert!(db.finish(&item.page.unwrap(), Some(data), false).is_err());
        assert_eq!(db.get(replacement.id).unwrap().status, "local");
        drop(db);
        std::fs::remove_file(path.with_extension("lock")).unwrap();
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn edit_snapshot_does_not_revert_later_page_or_summary() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let mut data = hamster_extract::identify("https://v.douyin.com/abc/").unwrap();
        let added = db.add(data.clone(), true).unwrap();
        let id = added.item.id;
        let patch: Edits = serde_json::from_value(serde_json::json!({"note":"只改笔记"})).unwrap();
        let auto = db.begin_summary(id, added.page.as_ref()).unwrap();
        data.title = "电饭煲蛋糕".into();
        data.tags.push("甜点".into());
        data.video.as_mut().unwrap().caption = Some(data.title.clone());
        db.finish(&added.page.unwrap(), Some(data.clone()), true)
            .unwrap();
        db.finish_summary(&auto, "model", Ok(saved_summary("蛋糕做法")))
            .unwrap();
        db.edit(id, patch).unwrap();
        let item = db.get(id).unwrap();
        assert_eq!(item.note, "只改笔记");
        assert_eq!(item.data.title, "电饭煲蛋糕");
        assert_eq!(item.data.tags, data.tags);
        assert!(!item.custom_caption);
        assert_eq!(item.summary.as_deref(), Some("蛋糕做法"));
        let old = db.begin_summary(id, None).unwrap();
        data.video.as_mut().unwrap().caption = Some("面包".into());
        db.finish(&db.retry(id).unwrap().1, Some(data), false)
            .unwrap();
        assert!(old.cancelled());
        let new = db.begin_summary(id, None).unwrap();
        db.finish_summary(&old, "model", Ok(saved_summary("旧内容")))
            .unwrap();
        let current = db.get(id).unwrap();
        assert!(current.summary.is_none() && current.summarizing);
        db.finish_summary(&new, "model", Ok(saved_summary("新内容")))
            .unwrap();
        assert_eq!(db.get(id).unwrap().summary.as_deref(), Some("新内容"));
    }

    #[tokio::test]
    async fn cancellation_drops_active_and_queued_work_and_blocks_late_writes() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let added = db
            .add(hamster_extract::identify(URL).unwrap(), true)
            .unwrap();
        let id = added.item.id;
        let task = db.begin_summary(id, added.page.as_ref()).unwrap();
        db.finish(&added.page.unwrap(), None, true).unwrap();
        let (ran, _) = tokio::join!(task.run(std::future::pending::<()>()), async {
            tokio::task::yield_now().await;
            assert_eq!(db.cancel_ai(true).unwrap(), vec![id]);
        });
        assert!(ran.is_none());
        assert!(
            task.run(async { panic!("cancelled work started") })
                .await
                .is_none()
        );
        let manual = db.begin_summary(id, None).unwrap();
        assert!(db.cancel_ai(true).unwrap().is_empty());
        let page = db.retry(id).unwrap().1;
        db.configure(Preferences {
            monitor: true,
            online: false,
        })
        .unwrap();
        assert!(manual.cancelled() && page.cancelled());
        assert!(db.begin_summary(id, None).is_err());
        assert!(db.retry(id).is_err());
        db.configure(Preferences {
            monitor: true,
            online: true,
        })
        .unwrap();
        assert!(page.cancelled() && !db.get(id).unwrap().summarizing);
        let next = db.retry(id).unwrap().1;
        assert!(db.begin_summary(id, Some(&page)).is_err());
        assert!(!db.get(id).unwrap().summarizing);
        db.remove(id).unwrap();
        assert!(next.cancelled());
        assert!(page.cancelled());
        assert!(db.changes(vec![id]).unwrap().is_empty());
    }

    #[test]
    fn read_only_database_failure_is_visible_and_retryable_without_restart() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let added = db
            .add(hamster_extract::identify(URL).unwrap(), true)
            .unwrap();
        let id = added.item.id;
        let summary = db.begin_summary(id, added.page.as_ref()).unwrap();
        db.db()
            .unwrap()
            .execute_batch("PRAGMA query_only=ON")
            .unwrap();
        assert!(db.finish(&added.page.unwrap(), None, true).is_err());
        assert!(
            db.finish_summary(&summary, "model", Ok(saved_summary("done")))
                .is_err()
        );
        let item = db.get(id).unwrap();
        assert!(item.sync_error.is_some() && !item.summarizing && item.status != "pending");
        db.db()
            .unwrap()
            .execute_batch("PRAGMA query_only=OFF")
            .unwrap();
        let (_, task) = db.retry(id).unwrap();
        db.finish(&task, None, false).unwrap();
        let summary = db.begin_summary(id, None).unwrap();
        db.finish_summary(&summary, "model", Ok(saved_summary("done")))
            .unwrap();
        assert!(db.get(id).unwrap().sync_error.is_none());
    }

    #[test]
    fn resolved_article_overrides_tentative_video_and_cover_versions_increase() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let added = db
            .add(
                hamster_extract::identify("https://b23.tv/xyz").unwrap(),
                true,
            )
            .unwrap();
        let id = added.item.id;
        let mut article =
            hamster_extract::identify("https://www.bilibili.com/read/cv123/").unwrap();
        article.image = Some("https://example.com/cover.jpg".into());
        article.confirmed_page = true;
        let mut task = added.page.unwrap();
        for version in 1..=2 {
            let (_, cover) = db
                .finish(&task, Some(article.clone()), false)
                .unwrap()
                .unwrap();
            db.set_cover(&cover, Some(vec![version])).unwrap();
            let item = db.changes(vec![id]).unwrap().remove(0);
            assert!(item.data.video.is_none());
            assert_eq!(item.cover_version, version as u64);
            assert_eq!(db.cover(id).unwrap(), Some(vec![version]));
            task = db.retry(id).unwrap().1;
        }
    }

    #[test]
    fn slow_metadata_respects_manual_changes() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let mut data = hamster_extract::identify(URL).unwrap();
        let added = db.add(data.clone(), true).unwrap();
        let id = added.item.id;
        assert!(db.retry(id).is_err());
        db.edit(
            id,
            Edits {
                title: Some("我的百科".into()),
                category: Some(data.category.clone()),
                tags: Some(vec!["#资料".into(), "资料".into()]),
                note: Some("日常查询".into()),
                caption: None,
            },
        )
        .unwrap();
        data.title = "另一个标题".into();
        data.category = "参考".into();
        data.image = Some("https://example.com/image".into());
        let (_, cover) = db
            .finish(&added.page.unwrap(), Some(data), false)
            .unwrap()
            .unwrap();
        db.set_cover(&cover, Some(vec![0, 1, 2])).unwrap();
        let saved = db.get(id).unwrap();
        assert_eq!(saved.data.title, "我的百科");
        assert_eq!(saved.data.tags, ["资料"]);
        assert_eq!(saved.data.category, "参考");
        assert_eq!(saved.note, "日常查询");
        assert_eq!(db.cover(id).unwrap(), Some(vec![0, 1, 2]));
    }
}
