use hamster_extract::Metadata;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

pub type Result<T> = std::result::Result<T, String>;

pub struct Library(Mutex<Connection>);
const CUSTOM_CAPTION: i32 = 8;
const CUSTOM_COVER: i32 = 16;

#[derive(Clone, Serialize, Debug)]
pub struct Bookmark {
    pub id: i64,
    #[serde(flatten)]
    pub data: Metadata,
    pub starred: bool,
    pub saved: i64,
    pub status: String,
    pub note: String,
    pub has_cover: bool,
    pub custom_cover: bool,
    pub custom_caption: bool,
    pub summary: Option<String>,
    pub summary_model: Option<String>,
    pub summarizing: bool,
    pub summary_error: Option<String>,
}

#[derive(Deserialize)]
pub struct Edits {
    pub title: String,
    pub category: String,
    pub tags: Vec<String>,
    pub note: String,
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
        starred: row.get(2)?,
        saved: row.get(3)?,
        status: row.get(4)?,
        note: row.get(5)?,
        has_cover: row.get(6)?,
        custom_cover: edited & CUSTOM_COVER != 0,
        custom_caption: edited & CUSTOM_CAPTION != 0,
        summary: row.get(7)?,
        summary_model: row.get(8)?,
        summarizing: row.get(9)?,
        summary_error: row.get(10)?,
    })
}

const SELECT: &str = "SELECT id,meta,starred,saved,status,note,cover IS NOT NULL,
    s.summary,s.model,coalesce(s.running,0),s.error,edited
    FROM links LEFT JOIN summaries AS s ON s.link_id=links.id";

fn find(db: &Connection, id: i64) -> Result<Bookmark> {
    db.query_row(&format!("{SELECT} WHERE id=?"), [id], decode)
        .optional()
        .map_err(db_error)?
        .ok_or_else(|| "这条收藏已删除".into())
}

impl Library {
    pub fn open(path: &Path) -> Result<Self> {
        let db = Connection::open(path).map_err(db_error)?;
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
               summary TEXT, model TEXT, running INTEGER NOT NULL, error TEXT
             );
             UPDATE summaries SET running=0,error='上次总结已中断，请重试' WHERE running=1;
             UPDATE links SET status='local' WHERE status='pending';",
        )
        .map_err(db_error)?;
        Ok(Self(Mutex::new(db)))
    }

    fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.0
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

    pub fn configure(&self, p: Preferences) -> Result<()> {
        self.db()?
            .execute(
                "UPDATE preferences SET monitor=?,online=? WHERE id=1",
                params![p.monitor, p.online],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn list(&self) -> Result<Vec<Bookmark>> {
        let db = self.db()?;
        let mut query = db
            .prepare(&format!("{SELECT} ORDER BY id DESC"))
            .map_err(db_error)?;
        query
            .query_map([], decode)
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
        find(&db, id)
    }

    pub fn add(&self, data: Metadata, online: bool) -> Result<Added> {
        let db = self.db()?;
        let status = if online { "pending" } else { "local" };
        let created = db
            .execute(
                "INSERT INTO links(url,meta,status) VALUES(?,?,?) ON CONFLICT(url) DO NOTHING",
                params![data.url, json(&data)?, status],
            )
            .map_err(db_error)?
            > 0;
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
            saved.author = saved.author.take().or(share.author);
            if saved.caption.is_none() && share.caption.is_some() && !item.custom_caption {
                saved.caption = share.caption;
                saved.from_share = true;
                if edited & 1 == 0 {
                    item.data.title = data.title;
                }
            }
            if edited & 4 == 0 {
                merge_tags(&mut item.data.tags, data.tags);
            }
            db.execute(
                "UPDATE links SET meta=? WHERE id=?",
                params![json(&item.data)?, item.id],
            )
            .map_err(db_error)?;
        }
        Ok(Added { item, created })
    }

    pub fn retry(&self, id: i64) -> Result<String> {
        let db = self.db()?;
        let item = find(&db, id)?;
        if item.status == "pending" {
            return Err("正在解析该链接".into());
        }
        db.execute("UPDATE links SET status='pending' WHERE id=?", [id])
            .map_err(db_error)?;
        Ok(item.data.url)
    }

    pub fn begin_summary(&self, id: i64) -> Result<()> {
        let db = self.db()?;
        find(&db, id)?;
        let changes = db
            .execute(
                "INSERT INTO summaries(link_id,running) VALUES(?,1)
             ON CONFLICT(link_id) DO UPDATE SET running=1,error=NULL WHERE running=0",
                [id],
            )
            .map_err(db_error)?;
        if changes == 0 {
            return Err("正在生成总结，请稍候".into());
        }
        Ok(())
    }

    // Never replace a good summary on retry failure or resurrect a deleted bookmark.
    pub fn finish_summary(&self, id: i64, model: &str, result: Result<String>) -> Result<()> {
        let db = self.db()?;
        match result {
            Ok(summary) => db.execute(
                "UPDATE summaries SET running=0,summary=?,model=?,error=NULL WHERE link_id=?",
                params![summary, model, id],
            ),
            Err(error) => db.execute(
                "UPDATE summaries SET running=0,error=? WHERE link_id=?",
                params![error, id],
            ),
        }
        .map_err(db_error)?;
        Ok(())
    }

    pub fn finish(&self, id: i64, remote: Option<Metadata>) -> Result<()> {
        let db = self.db()?;
        let current = find(&db, id)?.data;
        // A short link can land on a generic home page, login screen or app ad.
        let remote = remote.filter(|m| current.video.is_none() || m.video.is_some());
        if let Some(mut meta) = remote {
            let edited: i32 = db
                .query_row("SELECT edited FROM links WHERE id=?", [id], |r| r.get(0))
                .map_err(db_error)?;
            if let (Some(saved), Some(page)) = (current.video, meta.video.as_mut()) {
                let keep = edited & CUSTOM_CAPTION != 0
                    || (saved.caption.is_some() && (saved.from_share || page.caption.is_none()));
                if keep {
                    page.caption = saved.caption;
                    page.from_share = saved.from_share;
                    meta.title.clone_from(&current.title);
                }
                page.author = page.author.take().or(saved.author);
                let mut tags = current.tags.clone();
                merge_tags(&mut tags, meta.tags);
                meta.tags = tags;
                meta.image = meta.image.or(current.image);
            }
            // A slow response must never undo user edits or change the saved destination.
            meta.url = current.url;
            if edited & 1 != 0 {
                meta.title = current.title;
            }
            if edited & 2 != 0 {
                meta.category = current.category;
            }
            if edited & 4 != 0 {
                meta.tags = current.tags;
            }
            db.execute(
                "UPDATE links SET meta=?, status='ready' WHERE id=?",
                params![json(&meta)?, id],
            )
            .map_err(db_error)?;
        } else {
            db.execute("UPDATE links SET status='unavailable' WHERE id=?", [id])
                .map_err(db_error)?;
        }
        Ok(())
    }

    pub fn edit(&self, id: i64, edits: Edits) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction().map_err(db_error)?;
        let item = find(&tx, id)?;
        let mut meta = item.data;
        let title = edits.title.trim();
        let category = edits.category.trim();
        if title.is_empty() || title.chars().count() > 500 {
            return Err("请填写 1 到 500 个字的标题".into());
        }
        if category.is_empty() || category.chars().count() > 32 {
            return Err("请填写 1 到 32 个字的分类".into());
        }
        if edits.note.chars().count() > 5000 {
            return Err("笔记最多 5000 字".into());
        }
        let mut tags = Vec::new();
        for raw in &edits.tags {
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
        let mut mask = i32::from(meta.title != title)
            | (i32::from(meta.category != category) << 1)
            | (i32::from(meta.tags != tags) << 2);
        meta.title = title.to_string();
        if let (Some(video), Some(input)) = (meta.video.as_mut(), edits.caption) {
            let caption = input.trim();
            if caption.chars().count() > 2000 {
                return Err("视频文案最多 2000 字".into());
            }
            if video.caption.as_deref().unwrap_or("") != caption {
                if item.summarizing {
                    return Err("正在总结，完成后即可修改文案".into());
                }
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
        meta.category = category.to_string();
        meta.tags = tags;
        tx.execute(
            "UPDATE links SET meta=?,note=?,edited=(edited|?) WHERE id=?",
            params![json(&meta)?, edits.note.trim(), mask, id],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)
    }

    pub fn set_star(&self, id: i64, starred: bool) -> Result<()> {
        self.db()?
            .execute(
                "UPDATE links SET starred=? WHERE id=?",
                params![starred, id],
            )
            .map_err(db_error)?;
        Ok(())
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        self.db()?
            .execute("DELETE FROM links WHERE id=?", [id])
            .map_err(db_error)?;
        Ok(())
    }

    pub fn set_cover(&self, id: i64, url: &str, bytes: Vec<u8>) -> Result<()> {
        let db = self.db()?;
        let current = find(&db, id)?;
        if !current.custom_cover && current.data.image.as_deref() == Some(url) {
            db.execute("UPDATE links SET cover=? WHERE id=?", params![bytes, id])
                .map_err(db_error)?;
        }
        Ok(())
    }

    pub fn attach_cover(&self, id: i64, bytes: Vec<u8>) -> Result<()> {
        self.db()?
            .execute(
                "UPDATE links SET cover=?,edited=(edited|?) WHERE id=?",
                params![bytes, CUSTOM_COVER, id],
            )
            .map_err(db_error)?;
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
    use super::*;
    const URL: &str = "https://zh.wikipedia.org/wiki/Wikipedia:%E9%A6%96%E9%A1%B5";

    #[test]
    fn full_share_fills_missing_caption_and_survives_retries_and_manual_cover() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let url = "https://v.douyin.com/iAbcd12/";
        let original = hamster_extract::identify(url).unwrap();
        let id = db.add(original.clone(), true).unwrap().item.id;
        db.finish(id, None).unwrap();
        let share = hamster_extract::identify_share(&format!(
            "6.32 复制打开抖音，看看【小张的作品】如何用电饭煲做蛋糕 #甜点 {url} 03/23 abc:/"
        ))
        .unwrap();
        assert!(!db.already_saved(&share).unwrap());
        let duplicate = db.add(share.clone(), true).unwrap();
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
            id,
            Some(hamster_extract::identify("https://www.douyin.com/").unwrap()),
        )
        .unwrap();
        assert_eq!(db.get(id).unwrap().status, "unavailable");
        db.retry(id).unwrap();
        let mut page = original;
        page.image = Some("https://img.example/cover.jpg".to_string());
        db.finish(id, Some(page.clone())).unwrap();
        db.set_cover(id, "https://img.example/cover.jpg", vec![1, 2, 3])
            .unwrap();
        assert!(db.get(id).unwrap().has_cover);
        assert_eq!(db.get(id).unwrap().data.title, "如何用电饭煲做蛋糕");
        db.attach_cover(id, vec![9]).unwrap();
        db.begin_summary(id).unwrap();
        db.finish_summary(id, "model", Ok("蛋糕做法".into()))
            .unwrap();
        db.edit(
            id,
            Edits {
                title: "自制蛋糕".into(),
                category: "美食".into(),
                tags: vec!["烘焙".into()],
                note: "周末试试".into(),
                caption: Some("六寸蛋糕配方".into()),
            },
        )
        .unwrap();
        db.add(share, false).unwrap();
        db.finish(id, Some(page)).unwrap();
        db.set_cover(id, "https://img.example/cover.jpg", vec![3])
            .unwrap();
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
    fn summaries_survive_failed_retries_but_not_deletion() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let id = db
            .add(hamster_extract::identify(URL).unwrap(), false)
            .unwrap()
            .item
            .id;
        db.begin_summary(id).unwrap();
        assert!(db.begin_summary(id).is_err());
        assert!(db.list().unwrap()[0].summarizing);
        db.finish_summary(id, "claude-opus-5-5", Ok("百科全书首页。".into()))
            .unwrap();
        db.begin_summary(id).unwrap();
        db.finish_summary(id, "other", Err("超时".into())).unwrap();
        let entry = db.get(id).unwrap();
        assert_eq!(entry.summary.as_deref(), Some("百科全书首页。"));
        assert_eq!(entry.summary_model.as_deref(), Some("claude-opus-5-5"));
        assert!(!entry.summarizing);
        assert_eq!(entry.summary_error.as_deref(), Some("超时"));
        db.begin_summary(id).unwrap();
        db.remove(id).unwrap();
        db.finish_summary(id, "other", Ok("已经删掉".into()))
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
        db.begin_summary(id).unwrap();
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
        assert!(db.finish(id, Some(data)).is_err());
        assert_eq!(db.get(replacement.id).unwrap().status, "local");
        drop(db);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn slow_metadata_respects_manual_changes() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let mut data = hamster_extract::identify(URL).unwrap();
        let id = db.add(data.clone(), true).unwrap().item.id;
        assert!(db.retry(id).is_err());
        db.edit(
            id,
            Edits {
                title: "我的百科".into(),
                category: data.category.clone(),
                tags: vec!["#资料".into(), "资料".into()],
                note: "日常查询".into(),
                caption: None,
            },
        )
        .unwrap();
        data.title = "另一个标题".into();
        data.category = "参考".into();
        data.image = Some("https://example.com/image".into());
        db.finish(id, Some(data)).unwrap();
        db.set_cover(id, "https://example.com/image", vec![0, 1, 2])
            .unwrap();
        let saved = db.get(id).unwrap();
        assert_eq!(saved.data.title, "我的百科");
        assert_eq!(saved.data.tags, ["资料"]);
        assert_eq!(saved.data.category, "参考");
        assert_eq!(saved.note, "日常查询");
        assert_eq!(db.cover(id).unwrap(), Some(vec![0, 1, 2]));
    }
}
