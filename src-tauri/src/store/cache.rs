//! Optional local excerpts. Keeping them separate from metadata excludes them
//! from library listings, exports, backups, the trash and browser lookups.
use super::{Library, Result, Task, db_error};
use flate2::{Compression, Decompress, FlushDecompress, Status as Stream, write::ZlibEncoder};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::io::Write;

const LIMIT: u64 = 200 * 1024 * 1024;
const MAX_CHARS: usize = 12_000;
const MAX_RAW: usize = MAX_CHARS * 4;
const MAX_BLOB: usize = MAX_RAW + 1024;

#[derive(Serialize)]
pub struct Status {
    pub enabled: bool,
    pub bytes: u64,
    pub count: u64,
    pub limit: u64,
}

pub(super) fn init(db: &Connection) -> Result<()> {
    // Count compressed bytes incrementally, including cascades on deletion
    // and library replacement. The index also provides a monotone LRU clock.
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS article_settings(
            id INTEGER PRIMARY KEY CHECK(id=1),
            enabled INTEGER NOT NULL, epoch INTEGER NOT NULL,
            bytes INTEGER NOT NULL, entries INTEGER NOT NULL
         );
         INSERT OR IGNORE INTO article_settings VALUES(1,0,0,0,0);
         CREATE TABLE IF NOT EXISTS article_cache(
            link_id INTEGER PRIMARY KEY REFERENCES links(id) ON DELETE CASCADE,
            payload BLOB NOT NULL, touched INTEGER NOT NULL
         );
         CREATE INDEX IF NOT EXISTS article_lru ON article_cache(touched);
         CREATE TRIGGER IF NOT EXISTS article_added AFTER INSERT ON article_cache BEGIN
            UPDATE article_settings SET bytes=bytes+length(new.payload), entries=entries+1;
         END;
         CREATE TRIGGER IF NOT EXISTS article_changed AFTER UPDATE OF payload ON article_cache BEGIN
            UPDATE article_settings SET bytes=bytes+length(new.payload)-length(old.payload);
         END;
         CREATE TRIGGER IF NOT EXISTS article_removed AFTER DELETE ON article_cache BEGIN
            UPDATE article_settings SET bytes=bytes-length(old.payload), entries=entries-1;
         END;",
    )
    .map_err(db_error)
}

fn valid(text: &str) -> bool {
    text.len() <= MAX_RAW && text.chars().count() <= MAX_CHARS && !text.trim().is_empty()
}

fn encode(text: &str) -> Option<Vec<u8>> {
    if !valid(text) {
        return None;
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(text.as_bytes()).ok()?;
    encoder.finish().ok().filter(|data| data.len() <= MAX_BLOB)
}

fn decode(data: &[u8]) -> Option<String> {
    // Require a complete, checksum-verified stream and never grow the output
    // buffer in response to corrupt or unexpectedly large compressed input.
    let mut decoder = Decompress::new(true);
    let mut out = Vec::with_capacity(MAX_RAW + 1);
    let status = decoder
        .decompress_vec(data, &mut out, FlushDecompress::Finish)
        .ok()?;
    if status != Stream::StreamEnd || decoder.total_in() != data.len() as u64 {
        return None;
    }
    String::from_utf8(out).ok().filter(|s| valid(s))
}

fn trim(db: &Connection, limit: u64) -> rusqlite::Result<()> {
    while db.query_row("SELECT bytes FROM article_settings", [], |r| {
        r.get::<_, u64>(0)
    })? > limit
    {
        if db.execute(
            "DELETE FROM article_cache WHERE link_id=(
                SELECT link_id FROM article_cache ORDER BY touched LIMIT 1)",
            [],
        )? == 0
        {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        }
    }
    Ok(())
}

pub(super) fn epoch(db: &Connection) -> Option<i64> {
    db.query_row(
        "SELECT epoch FROM article_settings
         WHERE enabled AND (SELECT online FROM preferences)",
        [],
        |row| row.get(0),
    )
    .ok()
}

impl Library {
    pub fn cache_settings(&self, enabled: Option<bool>, clear: bool) -> Result<Status> {
        let mut db = self.db()?;
        let tx = db.db.transaction().map_err(db_error)?;
        if clear || enabled == Some(false) {
            // The epoch also invalidates responses still in flight when the
            // user clears an already empty cache or disables and re-enables it.
            tx.execute_batch(
                "DELETE FROM article_cache;
                 UPDATE article_settings SET epoch=epoch+1, bytes=0, entries=0;",
            )
            .map_err(db_error)?;
        }
        if let Some(enabled) = enabled {
            tx.execute("UPDATE article_settings SET enabled=?", [enabled])
                .map_err(db_error)?;
        }
        let result = tx
            .query_row(
                "SELECT enabled,bytes,entries FROM article_settings",
                [],
                |row| {
                    Ok(Status {
                        enabled: row.get(0)?,
                        bytes: row.get(1)?,
                        count: row.get(2)?,
                        limit: LIMIT,
                    })
                },
            )
            .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }

    pub fn cached_text(&self, task: &Task, url: &str) -> Option<String> {
        let epoch = task.cache_epoch?;
        let id = task.id;
        let db = self.db().ok()?;
        if task.cancelled() {
            return None;
        }
        let data: Option<Vec<u8>> = db
            .query_row(
                "SELECT CASE WHEN typeof(payload)='blob' AND length(payload)<=? THEN payload END
                 FROM article_cache JOIN links ON link_id=links.id
                 WHERE link_id=? AND url=? AND (SELECT enabled AND epoch=? FROM article_settings)
                 AND (SELECT online FROM preferences)",
                params![MAX_BLOB, id, url, epoch],
                |r| r.get(0),
            )
            .ok()?;
        let Some(text) = data.as_deref().and_then(decode) else {
            let _ = db.execute("DELETE FROM article_cache WHERE link_id=?", [id]);
            return None;
        };
        // Consecutive hits on the most recent article need no disk write.
        let _ = db.execute(
            "UPDATE article_cache SET touched=(SELECT max(touched)+1 FROM article_cache)
             WHERE link_id=? AND touched < (SELECT max(touched) FROM article_cache)",
            [id],
        );
        Some(text)
    }

    // Only HTTP excerpts can reach here. Cache errors must never prevent
    // saving a bookmark or generating a summary from a successful page read.
    pub fn cache_text(&self, task: &Task, url: &str, body: &str) {
        let Some(epoch) = task.cache_epoch else {
            return;
        };
        if task.cancelled() {
            return;
        }
        let Some(payload) = encode(body) else { return };
        let Ok(mut db) = self.db() else { return };
        // Recheck under the library lock after compression. A completed,
        // superseded or cancelled task cannot write to a restored bookmark.
        if task.cancelled() {
            return;
        }
        let Ok(tx) = db.db.transaction() else { return };
        if let Ok(1) = tx.execute(
            "INSERT INTO article_cache(link_id,payload,touched)
             SELECT id,?,(SELECT coalesce(max(touched),0)+1 FROM article_cache)
             FROM links WHERE id=? AND url=? AND (SELECT online FROM preferences)
             AND (SELECT enabled AND epoch=? FROM article_settings)
             ON CONFLICT(link_id) DO UPDATE SET payload=excluded.payload, touched=excluded.touched",
            params![payload, task.id, url, epoch],
        ) && trim(&tx, LIMIT).is_ok()
        {
            let _ = tx.commit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Preferences, archive::Archive};
    use std::path::Path;

    const PAGE: &str = "https://example.org/paper";

    fn library() -> Library {
        let db = Library::open(Path::new(":memory:")).unwrap();
        db.cache_settings(Some(true), false).unwrap();
        db
    }

    fn add(db: &Library, url: &str) -> Task {
        db.add(hamster_extract::identify(url).unwrap(), true)
            .unwrap()
            .page
            .unwrap()
    }

    fn size(db: &Library) -> (u64, u64) {
        let status = db.cache_settings(None, false).unwrap();
        (status.count, status.bytes)
    }

    #[test]
    fn opt_in_and_compressed_data_persist_until_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let db = Library::open(&path).unwrap();
        let status = db.cache_settings(None, false).unwrap();
        assert!(!status.enabled);
        assert_eq!(status.limit, 200 * 1024 * 1024);
        db.cache_settings(Some(true), false).unwrap();
        let task = add(&db, PAGE);
        let body = "🐹".repeat(MAX_CHARS);
        db.cache_text(&task, PAGE, &body);
        assert!(size(&db).1 < body.len() as u64);
        db.finish(&task, None, false).unwrap();
        drop(db);

        let db = Library::open(&path).unwrap();
        let summary = db.begin_summary(task.id, None).unwrap();
        assert_eq!(db.cached_text(&summary, PAGE).unwrap(), body);
        assert!(!db.cache_settings(Some(false), false).unwrap().enabled);
        assert_eq!(size(&db), (0, 0));
        db.cache_settings(Some(true), false).unwrap();
        db.cache_text(&summary, PAGE, "delayed response");
        assert_eq!(size(&db), (0, 0));
    }

    #[test]
    fn queuing_without_consent_cannot_grant_later_access() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let page = add(&db, PAGE);
        let summary = db.begin_summary(page.id, Some(&page)).unwrap();
        assert!(page.cache_epoch.is_none() && summary.cache_epoch.is_none());
        db.cache_settings(Some(true), false).unwrap();
        db.cache_text(&page, PAGE, "queued page");
        db.cache_text(&summary, PAGE, "queued summary");
        assert_eq!(size(&db), (0, 0));
        db.finish(&page, None, true).unwrap();
        db.finish_summary(&summary, "model", Err("no text".into()))
            .unwrap();
        let new = db.begin_summary(page.id, None).unwrap();
        db.cache_text(&new, PAGE, "new task");
        assert_eq!(db.cached_text(&new, PAGE).as_deref(), Some("new task"));
        assert!(db.cached_text(&summary, PAGE).is_none());
    }

    #[test]
    fn clearing_rejects_both_queued_and_in_flight_fetches() {
        let db = library();
        let page = add(&db, PAGE);
        let summary = db.begin_summary(page.id, Some(&page)).unwrap();
        assert!(page.cache_epoch.is_some());
        assert_eq!(page.cache_epoch, summary.cache_epoch);
        assert!(db.cache_settings(None, true).unwrap().enabled);
        assert!(!page.cancelled() && !summary.cancelled());
        db.cache_text(&page, PAGE, "response in flight");
        db.cache_text(&summary, PAGE, "started after clear");
        assert_eq!(size(&db), (0, 0));
        db.finish(&page, None, true).unwrap();
        db.finish_summary(&summary, "model", Err("no text".into()))
            .unwrap();
        let next = db.begin_summary(page.id, None).unwrap();
        assert_ne!(next.cache_epoch, page.cache_epoch);
        db.cache_text(&next, PAGE, "fresh");
        assert_eq!(size(&db).0, 1);
    }

    #[test]
    fn deleted_restored_and_cancelled_tasks_cannot_populate_the_cache() {
        let db = library();
        let task = add(&db, PAGE);
        db.cache_text(&task, "https://example.org/another", "wrong URL");
        assert_eq!(size(&db), (0, 0));
        db.cache_text(&task, PAGE, "cached before delete");
        assert_eq!(size(&db).0, 1);
        db.remove(task.id).unwrap();
        assert_eq!(size(&db), (0, 0));
        assert_eq!(db.undo(&[task.id], false).unwrap(), 1);
        db.cache_text(&task, PAGE, "late response");
        assert_eq!(size(&db), (0, 0));
        let new = db.begin_summary(task.id, None).unwrap();
        db.cache_text(&new, PAGE, "fresh");
        assert!(
            db.cached_text(&new, "https://example.org/another")
                .is_none()
        );
        db.configure(Preferences {
            online: false,
            monitor: false,
        })
        .unwrap();
        assert!(epoch(&db.db().unwrap()).is_none());
        assert!(db.cached_text(&new, PAGE).is_none());
        db.configure(Preferences {
            online: true,
            monitor: false,
        })
        .unwrap();
        db.cache_text(&new, PAGE, "cancelled");
        let current = db.begin_summary(task.id, None).unwrap();
        assert_eq!(db.cached_text(&current, PAGE).unwrap(), "fresh");
    }

    #[test]
    fn compressed_size_replacement_and_lru_follow_reads() {
        let db = library();
        let first = add(&db, PAGE);
        let second = add(&db, "https://example.org/second");
        db.cache_text(&first, PAGE, "old");
        db.cache_text(&first, PAGE, "replacement");
        db.cache_text(&second, "https://example.org/second", "second");
        let first_size = encode("replacement").unwrap().len() as u64;
        assert_eq!(
            size(&db),
            (2, first_size + encode("second").unwrap().len() as u64)
        );
        assert_eq!(db.cached_text(&first, PAGE).unwrap(), "replacement");
        trim(&db.db().unwrap(), first_size).unwrap();
        assert_eq!(size(&db), (1, first_size));
        assert!(
            db.cached_text(&second, "https://example.org/second")
                .is_none()
        );
        assert_eq!(db.cached_text(&first, PAGE).unwrap(), "replacement");
    }

    #[test]
    fn malformed_or_oversized_payloads_are_misses_and_removed() {
        let db = library();
        let task = add(&db, PAGE);
        let mut truncated = encode("incomplete").unwrap();
        truncated.pop();
        let mut bomb = ZlibEncoder::new(Vec::new(), Compression::fast());
        bomb.write_all(&vec![b'x'; MAX_RAW * 10]).unwrap();
        for data in [
            truncated,
            vec![1, 2, 3],
            vec![0; MAX_BLOB + 1],
            bomb.finish().unwrap(),
        ] {
            db.cache_text(&task, PAGE, "valid");
            db.db()
                .unwrap()
                .execute("UPDATE article_cache SET payload=?", [data])
                .unwrap();
            assert!(db.cached_text(&task, PAGE).is_none());
            assert_eq!(size(&db), (0, 0));
        }
        db.cache_text(&task, PAGE, &"x".repeat(MAX_CHARS + 1));
        db.cache_text(&task, PAGE, "   ");
        assert_eq!(size(&db), (0, 0));
    }

    #[test]
    fn archive_excludes_excerpts_and_replacing_the_library_drops_old_payloads() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("export.json");
        let db = library();
        let task = add(&db, PAGE);
        db.cache_text(&task, PAGE, "private excerpt");
        db.finish(&task, None, false).unwrap();
        db.export_file(&file, false).unwrap();
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(!raw.contains("private excerpt") && !raw.contains("payload"));
        assert_eq!(size(&db).0, 1);
        let doc = Archive::read(&file).unwrap();
        assert_eq!(db.restore(&doc, true, dir.path()).unwrap(), 1);
        assert_eq!(size(&db), (0, 0));
    }
}
