//! Bookmark sync between the desktop library and the companion browser
//! extension. The extension keeps its own copy of tags, notes and titles for
//! in-page hover tags; edits are last-write-wins by millisecond timestamp.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const BRIDGE_PORT: u16 = 47821;
const MAX_BATCH: usize = 500;
const MAX_NOTE: usize = 5000;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionEdit {
    pub url: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Client edit time in milliseconds since the epoch.
    #[serde(default)]
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionBookmark {
    pub url: String,
    pub title: String,
    pub site: String,
    pub category: String,
    pub note: String,
    pub tags: Vec<String>,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionDeleted {
    pub url: String,
    pub deleted_at: i64,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    #[serde(default)]
    pub since: i64,
    #[serde(default)]
    pub bookmarks: Vec<ExtensionEdit>,
    #[serde(default)]
    pub deletes: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    pub cursor: i64,
    pub bookmarks: Vec<ExtensionBookmark>,
    pub deleted: Vec<ExtensionDeleted>,
    pub applied: usize,
    /// Row IDs changed by this request, for desktop UI notifications.
    #[serde(skip)]
    pub changed: Vec<i64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    pub item: ExtensionBookmark,
    pub created: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeStatus {
    pub connected: bool,
    pub port: u16,
    pub token: String,
    pub last_seen: i64,
    pub extension_version: Option<String>,
}

const EXT_SELECT: &str = "SELECT id,meta,note,updated_at FROM links";

fn bookmark(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExtensionBookmark> {
    let raw: String = row.get(1)?;
    let data: Metadata = serde_json::from_str(&raw).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(ExtensionBookmark {
        url: data.url,
        title: data.title,
        site: data.site,
        category: data.category,
        note: row.get(2)?,
        tags: data.tags,
        updated_at: row.get(3)?,
    })
}

fn clean_title(input: Option<&str>) -> Option<String> {
    input
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 500)
        .map(str::to_owned)
}

impl Library {
    /// Stable per-install connection code. Never leaves the local machine
    /// except through the desktop UI that the user copies from.
    pub fn bridge_token(&self) -> Result<String> {
        let db = self.db()?;
        let existing: Option<String> = db
            .query_row("SELECT token FROM bridge_meta WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(db_error)?;
        if let Some(token) = existing {
            return Ok(token);
        }
        let token = uuid::Uuid::new_v4().simple().to_string();
        db.execute(
            "INSERT INTO bridge_meta(id,token) VALUES(1,?) ON CONFLICT(id) DO NOTHING",
            [&token],
        )
        .map_err(db_error)?;
        db.query_row("SELECT token FROM bridge_meta WHERE id=1", [], |r| r.get(0))
            .map_err(db_error)
    }

    pub fn bridge_status(&self) -> Result<BridgeStatus> {
        let token = self.bridge_token()?;
        let db = self.db()?;
        let (last_seen, extension_version): (i64, Option<String>) = db
            .query_row(
                "SELECT last_seen,extension_version FROM bridge_meta WHERE id=1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(db_error)?;
        Ok(BridgeStatus {
            connected: last_seen > 0 && now_ms() - last_seen < 5 * 60 * 1000,
            port: BRIDGE_PORT,
            token,
            last_seen,
            extension_version,
        })
    }

    pub fn bridge_touch(&self, version: Option<&str>) -> Result<()> {
        let db = self.db()?;
        let version = version
            .map(str::trim)
            .filter(|v| !v.is_empty() && v.len() <= 64);
        db.execute(
            "UPDATE bridge_meta SET last_seen=?, extension_version=coalesce(?,extension_version) WHERE id=1",
            params![now_ms(), version],
        )
        .map_err(db_error)?;
        Ok(())
    }

    /// Replace the connection code so a previously configured extension must
    /// be paired again. Used from the desktop settings dialog.
    pub fn reset_bridge_token(&self) -> Result<()> {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let db = self.db()?;
        db.execute(
            "UPDATE bridge_meta SET token=?, last_seen=0, extension_version=NULL WHERE id=1",
            [&token],
        )
        .map_err(db_error)?;
        Ok(())
    }

    /// One-click save from the extension. A new URL goes through the normal
    /// page-enrichment path; an existing row only fills or updates tags/note.
    pub fn extension_save(
        &self,
        url: &str,
        title: Option<&str>,
        note: &str,
        tags: &[String],
    ) -> Result<(SaveResult, Option<Task>, i64)> {
        let mut data = hamster_extract::identify(url)?;
        let note = note.trim();
        if note.chars().count() > MAX_NOTE {
            return Err("笔记最多 5000 字".into());
        }
        let tags = clean_tags(tags)?;
        let now = now_ms();
        let mut db = self.db()?;
        let existing: Option<i64> = db
            .query_row("SELECT id FROM links WHERE url=?", [&data.url], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_error)?;
        if let Some(saved_id) = existing {
            let mut item = find(&db, saved_id)?;
            let mut changed = false;
            let mut mask = 0;
            let mut meta = item.data.clone();
            if !tags.is_empty() && tags != meta.tags {
                meta.tags = tags;
                mask |= 4;
                changed = true;
            }
            if !note.is_empty() && note != item.note {
                item.note = note.to_owned();
                changed = true;
            }
            if changed {
                db.execute(
                    "UPDATE links SET meta=?,note=?,edited=(edited|?),updated_at=? WHERE id=?",
                    params![json(&meta)?, item.note, mask, now, item.id],
                )
                .map_err(db_error)?;
                db.jobs.remove(&(item.id, Work::Organize));
                db.failures.remove(&(item.id, Work::Organize));
            }
            let item_id = item.id;
            let item = db
                .query_row(&format!("{EXT_SELECT} WHERE id=?"), [item.id], bookmark)
                .map_err(db_error)?;
            return Ok((
                SaveResult {
                    item,
                    created: false,
                },
                None,
                item_id,
            ));
        }
        if let Some(title) = clean_title(title) {
            data.title = title;
        }
        for tag in tags {
            if data.tags.len() < 24 && !data.tags.contains(&tag) {
                data.tags.push(tag);
            }
        }
        let online = db.online()?;
        let tx = db.db.transaction().map_err(db_error)?;
        let added = tx
            .execute(
                "INSERT INTO links(url,meta,status,note,updated_at) VALUES(?,?,'local',?,?) ON CONFLICT(url) DO NOTHING",
                params![data.url, json(&data)?, note, now],
            )
            .map_err(db_error)?;
        tx.execute("DELETE FROM tombstones WHERE url=?", [&data.url])
            .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        let created = added > 0;
        let item = db
            .query_row(&format!("{SELECT} WHERE url=?"), [&data.url], decode)
            .map_err(db_error)?;
        let page = (created && online).then(|| db.start(item.id, Work::Page, false));
        let item_id = item.id;
        let item = db
            .query_row(&format!("{EXT_SELECT} WHERE id=?"), [item.id], bookmark)
            .map_err(db_error)?;
        Ok((SaveResult { item, created }, page, item_id))
    }

    /// Undo/delete from the extension: move the bookmark to the desktop trash
    /// and record a tombstone so the extension drops its hover state.
    pub fn extension_delete(&self, url: &str) -> Result<Option<i64>> {
        let data = hamster_extract::identify(url)?;
        let mut db = self.db()?;
        let existing: Option<i64> = db
            .query_row("SELECT id FROM links WHERE url=?", [&data.url], |r| {
                r.get(0)
            })
            .optional()
            .map_err(db_error)?;
        let Some(id) = existing else {
            return Ok(None);
        };
        Self::archive_deleted(&mut db, &[id])?;
        Ok(Some(id))
    }

    /// Apply extension edits (last-write-wins per bookmark) and return every
    /// change the extension has not seen, plus authoritative rows for the
    /// URLs it sent so stale local edits converge immediately.
    pub fn extension_sync(&self, request: SyncRequest) -> Result<SyncResult> {
        if request.bookmarks.len() > MAX_BATCH {
            return Err("单次同步最多 500 条".into());
        }
        let since = request.since.clamp(0, 253_402_300_799_999);
        let mut db = self.db()?;
        let mut applied = 0;
        let mut echo = HashSet::new();
        let mut changed = Vec::new();
        let mut deleted_urls = HashSet::new();
        if request.deletes.len() > MAX_BATCH {
            return Err("单次同步最多 500 条".into());
        }
        {
            let tx = db.db.transaction().map_err(db_error)?;
            for url in &request.deletes {
                let Ok(data) = hamster_extract::identify(url) else {
                    continue;
                };
                deleted_urls.insert(data.url.clone());
                let existing: Option<i64> = tx
                    .query_row("SELECT id FROM links WHERE url=?", [&data.url], |r| {
                        r.get(0)
                    })
                    .optional()
                    .map_err(db_error)?;
                if let Some(id) = existing {
                    tx.execute("DELETE FROM links WHERE id=?", [id])
                        .map_err(db_error)?;
                    applied += 1;
                    changed.push(id);
                }
                tx.execute(
                    "INSERT INTO tombstones(url,deleted_at) VALUES(?,?)
                     ON CONFLICT(url) DO UPDATE SET deleted_at=excluded.deleted_at",
                    params![data.url, now_ms()],
                )
                .map_err(db_error)?;
            }
            for input in &request.bookmarks {
                let Ok(data) = hamster_extract::identify(&input.url) else {
                    continue;
                };
                let url = data.url.clone();
                echo.insert(url.clone());
                let Ok(tags) = clean_tags(&input.tags) else {
                    continue;
                };
                let note = input.note.trim();
                if note.chars().count() > MAX_NOTE || input.updated_at <= 0 {
                    continue;
                }
                let existing: Option<(i64, i64, String, String)> = tx
                    .query_row(
                        "SELECT id,updated_at,meta,note FROM links WHERE url=?",
                        [&url],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                    )
                    .optional()
                    .map_err(db_error)?;
                if let Some((id, local_at, raw, local_note)) = existing {
                    if input.updated_at <= local_at {
                        continue;
                    }
                    let mut meta: Metadata =
                        serde_json::from_str(&raw).map_err(|_| "收藏数据有误")?;
                    let mut modified = false;
                    let mut mask = 0;
                    if meta.tags != tags {
                        meta.tags = tags;
                        mask |= 4;
                        modified = true;
                    }
                    if local_note != note {
                        modified = true;
                    }
                    if modified {
                        tx.execute(
                            "UPDATE links SET meta=?,note=?,edited=(edited|?),updated_at=? WHERE id=?",
                            params![json(&meta)?, note, mask, input.updated_at, id],
                        )
                        .map_err(db_error)?;
                        applied += 1;
                        changed.push(id);
                    }
                } else {
                    let mut meta = data;
                    if let Some(title) = clean_title(input.title.as_deref()) {
                        meta.title = title;
                    }
                    for tag in tags {
                        if meta.tags.len() < 24 && !meta.tags.contains(&tag) {
                            meta.tags.push(tag);
                        }
                    }
                    tx.execute(
                        "INSERT INTO links(url,meta,status,note,updated_at) VALUES(?,?,'local',?,?) ON CONFLICT(url) DO NOTHING",
                        params![meta.url, json(&meta)?, note, input.updated_at],
                    )
                    .map_err(db_error)?;
                    tx.execute("DELETE FROM tombstones WHERE url=?", [&meta.url])
                        .map_err(db_error)?;
                    applied += 1;
                    if let Ok(id) =
                        tx.query_row("SELECT id FROM links WHERE url=?", [&meta.url], |r| {
                            r.get(0)
                        })
                    {
                        changed.push(id);
                    }
                }
            }
            tx.commit().map_err(db_error)?;
        }

        let cursor = now_ms().saturating_sub(1).max(since);
        let mut bookmarks: Vec<ExtensionBookmark> = db
            .prepare(&format!(
                "{EXT_SELECT} WHERE updated_at>? ORDER BY updated_at,id"
            ))
            .map_err(db_error)?
            .query_map([since], bookmark)
            .map_err(db_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_error)?;
        let mut seen: HashSet<String> = bookmarks.iter().map(|b| b.url.clone()).collect();
        let mut query = db
            .prepare_cached(&format!("{EXT_SELECT} WHERE url=?"))
            .map_err(db_error)?;
        for url in &echo {
            // Deleted URLs should not be echoed back; the extension already removed them.
            if seen.insert(url.clone())
                && let Some(row) = query
                    .query_row([url], bookmark)
                    .optional()
                    .map_err(db_error)?
            {
                bookmarks.push(row);
            }
        }
        bookmarks.retain(|b| !deleted_urls.contains(&b.url));
        let deleted: Vec<ExtensionDeleted> = db
            .prepare("SELECT url,deleted_at FROM tombstones WHERE deleted_at>? ORDER BY deleted_at")
            .map_err(db_error)?
            .query_map([since], |r| {
                Ok(ExtensionDeleted {
                    url: r.get(0)?,
                    deleted_at: r.get(1)?,
                })
            })
            .map_err(db_error)?
            .collect::<rusqlite::Result<_>>()
            .map_err(db_error)?;
        let deleted = deleted
            .into_iter()
            .filter(|d| !echo.contains(&d.url))
            .collect();
        Ok(SyncResult {
            cursor,
            bookmarks,
            deleted,
            applied,
            changed,
        })
    }
}
