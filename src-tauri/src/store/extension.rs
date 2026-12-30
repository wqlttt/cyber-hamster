//! Per-URL bookmark editing over the existing local browser connection.
use super::*;

pub const CONFLICT: &str = "收藏已变更或已删除，请重新读取后再编辑。";
pub const UNDO_EXPIRED: &str = "收藏已变更或已过撤销时间，请到仓鼠中查看。";

// Keep revision and undo grants only for this desktop session. A change from
// any writer, including bulk edit and delete/restore, invalidates both in the
// same transaction. A rolled-back edit leaves the previous grants intact.
pub(super) fn init(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TEMP TABLE browser_versions(
             id INTEGER PRIMARY KEY, revision TEXT NOT NULL DEFAULT(lower(hex(randomblob(16)))),
             token TEXT, expires INTEGER
         );
         CREATE TEMP TRIGGER browser_edit AFTER UPDATE ON main.links BEGIN
             DELETE FROM browser_versions WHERE id=old.id;
         END;
         CREATE TEMP TRIGGER browser_remove AFTER DELETE ON main.links BEGIN
             DELETE FROM browser_versions WHERE id=old.id;
         END;",
    )
    .map_err(db_error)
}

#[derive(Serialize)]
pub struct SharedBookmark {
    #[serde(skip)]
    pub id: i64,
    url: String,
    title: String,
    tags: Vec<String>,
    note: String,
    revision: String,
}

fn snapshot(db: &Connection, url: &str) -> Result<Option<SharedBookmark>> {
    db.execute(
        "INSERT OR IGNORE INTO browser_versions(id) SELECT id FROM links WHERE url=?",
        [url],
    )
    .map_err(db_error)?;
    db.query_row(
        "SELECT id, meta, note, revision FROM links JOIN browser_versions USING(id) WHERE url=?",
        [url],
        |row| {
            let data = metadata(row, 1)?;
            Ok(SharedBookmark {
                id: row.get(0)?,
                url: data.url,
                title: data.title,
                tags: data.tags,
                note: row.get(2)?,
                revision: row.get(3)?,
            })
        },
    )
    .optional()
    .map_err(db_error)
}

impl Library {
    pub fn browser_lookup(&self, url: &str) -> Result<Option<SharedBookmark>> {
        let data = hamster_extract::identify(url)?;
        let db = self.db()?;
        snapshot(&db, &data.url)
    }

    pub fn browser_save(
        &self,
        url: String,
        title: String,
    ) -> Result<(SharedBookmark, Option<String>)> {
        let mut db = self.db()?;
        let tx = db.db.transaction().map_err(db_error)?;
        let draft = group::LinkDraft {
            url,
            title,
            note: String::new(),
        };
        let (url, created) = group::insert_draft(&tx, &category::read(&tx)?, draft, None)?;
        let entry = snapshot(&tx, &url)?.ok_or(CONFLICT)?;
        let token = created.then(|| uuid::Uuid::new_v4().to_string());
        if let Some(token) = &token {
            tx.execute(
                "UPDATE browser_versions SET token=?, expires=unixepoch()+120 WHERE id=?",
                params![token, entry.id],
            )
            .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok((entry, token))
    }

    pub fn browser_edit(
        &self,
        url: &str,
        revision: &str,
        tags: Vec<String>,
        note: String,
    ) -> Result<SharedBookmark> {
        let url = hamster_extract::identify(url)?.url;
        if tags.len() > 24 {
            return Err("每条收藏最多 24 个标签".into());
        }
        let mut db = self.db()?;
        let tx = db.db.transaction().map_err(db_error)?;
        let id = tx
            .query_row(
                "SELECT id FROM links JOIN browser_versions USING(id) WHERE url=? AND revision=?",
                params![url, revision],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(CONFLICT)?;
        let edits = Edits {
            tags: Some(tags),
            note: Some(note),
            ..Default::default()
        };
        let mask = Self::apply_edit(&tx, id, edits)?;
        let entry = snapshot(&tx, &url)?.ok_or(CONFLICT)?;
        tx.commit().map_err(db_error)?;
        Self::invalidate_edit(&mut db, id, mask);
        Ok(entry)
    }

    pub fn browser_undo(&self, url: &str, token: &str) -> Result<i64> {
        let url = hamster_extract::identify(url)?.url;
        let mut db = self.db()?;
        // Hold the library lock through archive_deleted. A desktop edit cannot
        // slip between the check and moving this exact new item to the trash.
        let id: i64 = db
            .query_row(
                "SELECT id FROM links JOIN browser_versions USING(id)
                 WHERE url=? AND token=? AND expires > unixepoch()
                   AND NOT EXISTS(SELECT 1 FROM summaries WHERE link_id=links.id)",
                params![url, token],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_error)?
            .ok_or(UNDO_EXPIRED)?;
        if db
            .jobs
            .keys()
            .chain(db.failures.keys())
            .any(|(key, _)| *key == id)
        {
            return Err(UNDO_EXPIRED.into());
        }
        Self::archive_deleted(&mut db, &[id])?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const PAGE: &str = "https://example.org/one";

    #[test]
    fn expired_or_previous_session_grants_do_not_authorize_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let db = Library::open(&path).unwrap();
        let (saved, token) = db.browser_save(PAGE.into(), "标题".into()).unwrap();
        let token = token.unwrap();
        db.db()
            .unwrap()
            .execute("UPDATE browser_versions SET expires=unixepoch()-1", [])
            .unwrap();
        assert!(db.browser_undo(PAGE, &token).is_err());
        let other = "https://example.org/two";
        let (_, token) = db.browser_save(other.into(), "另一篇".into()).unwrap();
        drop(db);
        let db = Library::open(&path).unwrap();
        assert!(db.browser_undo(other, &token.unwrap()).is_err());
        let latest = db.browser_lookup(PAGE).unwrap().unwrap();
        assert_ne!(saved.revision, latest.revision);
        assert!(db.trash().unwrap().is_empty());
        assert_eq!(db.list().unwrap().len(), 2);
    }

    #[test]
    fn cannot_undo_over_new_desktop_work() {
        let db = Library::open(Path::new(":memory:")).unwrap();
        let (saved, token) = db.browser_save(PAGE.into(), String::new()).unwrap();
        let token = token.unwrap();
        let task = db.begin_summary(saved.id, None).unwrap();
        assert!(db.browser_undo(PAGE, &token).is_err());
        db.finish_summary(
            &task,
            "local",
            Ok(crate::messages::Summary {
                text: "摘要".into(),
                source: "local",
            }),
        )
        .unwrap();
        assert!(db.browser_undo(PAGE, &token).is_err());
        assert_eq!(db.get(saved.id).unwrap().summary.as_deref(), Some("摘要"));
    }
}
