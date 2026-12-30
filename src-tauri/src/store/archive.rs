//! Portable data only. Never read the separate profiles database, credentials,
//! permissions or full web page bodies when producing a backup.
use super::{
    category::Catalog,
    group::{Collection, folders, validate_tree},
    *,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::{
    collections::HashSet,
    fs,
    io::{BufWriter, Read, Write},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_BYTES: u64 = 256 * 1024 * 1024;
const FORMAT: &str = "cyber-hamster";
const INVALID: &str = "备份内容有误或版本不受支持，收藏库未更改";
const FILE_ERROR: &str = "无法读写备份文件，请检查权限和剩余空间";

#[derive(Serialize, Deserialize)]
struct Record {
    data: Metadata,
    starred: bool,
    saved: i64,
    status: String,
    note: String,
    edited: i32,
    collection_id: Option<i64>,
    health: Option<String>,
    checked_at: Option<i64>,
    summary: Option<String>,
    model: Option<String>,
    source: Option<String>,
    cover: Option<String>,
}

#[derive(Deserialize)]
pub struct Archive {
    format: String,
    version: u32,
    pub created: u64,
    collections: Vec<Collection>,
    // Older v1 files predate the catalog. Reject explicit null or malformed
    // catalogs instead of silently rebuilding them from nonempty categories.
    #[serde(default, deserialize_with = "present_catalog")]
    categories: Option<Catalog>,
    items: Vec<Record>,
}

fn present_catalog<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> std::result::Result<Option<Catalog>, D::Error> {
    Catalog::deserialize(deserializer).map(Some)
}

#[derive(Serialize)]
pub struct TrashItem {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub deleted: i64,
}

#[derive(Serialize)]
pub struct BackupFile {
    name: String,
    time: u64,
    size: u64,
}

#[derive(Serialize)]
pub struct Backups {
    pub enabled: bool,
    pub files: Vec<BackupFile>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn record(row: &rusqlite::Row<'_>) -> rusqlite::Result<Record> {
    let item = decode(row)?;
    Ok(Record {
        data: item.data,
        starred: item.starred,
        saved: item.saved,
        status: item.status,
        note: item.note,
        edited: row.get(11)?,
        collection_id: item.collection_id,
        health: item.health,
        checked_at: item.checked_at,
        summary: item.summary,
        model: item.summary_model,
        source: item.summary_source,
        cover: row
            .get::<_, Option<Vec<u8>>>(17)?
            .map(|v| STANDARD.encode(v)),
    })
}

fn record_sql() -> String {
    SELECT.replace("FROM links", ",cover FROM links")
}

impl Record {
    fn validate(&self) -> Result<()> {
        let m = &self.data;
        if hamster_extract::identify(&m.url).is_err()
            || m.title.trim().is_empty()
            || m.title.chars().count() > 500
            || m.category.trim().is_empty()
            || m.category.chars().count() > 32
            || m.tags.len() > 24
            || m.tags.iter().any(|s| s.chars().count() > 64)
            || self.note.chars().count() > 5000
            || self.edited & !255 != 0
            || self.health.is_some() != self.checked_at.is_some()
            || self
                .health
                .as_deref()
                .is_some_and(|s| !matches!(s, "ok" | "gone" | "restricted" | "unknown"))
            || self
                .checked_at
                .is_some_and(|time| !(0..=253402300799).contains(&time))
            || self.model.as_ref().is_some_and(|s| s.len() > 2048)
            || m.video
                .as_ref()
                .and_then(|v| v.author.as_ref())
                .is_some_and(|s| s.len() > 2048)
            || self.saved < 0
            || self.saved > 253402300799
            || !matches!(self.status.as_str(), "ready" | "local" | "unavailable")
            || self.source.as_deref().is_some_and(|s| {
                !matches!(
                    s,
                    "local" | "cache" | "chrome" | "client" | "server" | "intro" | "video"
                )
            })
            || self
                .cover
                .as_ref()
                .is_some_and(|s| s.len() > 4 * 1024 * 1024)
            || m.video
                .as_ref()
                .and_then(|v| v.caption.as_ref())
                .is_some_and(|s| s.chars().count() > 2000)
            || self.summary.as_ref().is_some_and(|s| s.len() > 8192)
            || m.site.len() > 8192
            || m.description.len() > 32768
            || m.image.as_ref().is_some_and(|s| s.len() > 8192)
        {
            return Err(INVALID.into());
        }
        if let Some(encoded) = &self.cover {
            let raw = STANDARD.decode(encoded).map_err(|_| INVALID)?;
            let (w, h) = image::ImageReader::with_format(
                std::io::Cursor::new(&raw),
                image::ImageFormat::Jpeg,
            )
            .into_dimensions()
            .map_err(|_| INVALID)?;
            if w > 650
                || h > 420
                || w == 0
                || h == 0
                || image::load_from_memory_with_format(&raw, image::ImageFormat::Jpeg).is_err()
            {
                return Err(INVALID.into());
            }
        }
        Ok(())
    }

    // New row IDs after a file restore prevent old background callbacks from
    // being mistaken for work on a different bookmark.
    fn insert(
        &self,
        tx: &Connection,
        folder: Option<i64>,
        original_id: Option<i64>,
        category: Option<&str>,
    ) -> Result<Option<i64>> {
        let mut data = std::borrow::Cow::Borrowed(&self.data);
        if let Some(name) = category.filter(|name| *name != self.data.category) {
            data.to_mut().category = name.to_owned();
        }
        let cover = self
            .cover
            .as_ref()
            .map(|s| STANDARD.decode(s))
            .transpose()
            .map_err(|_| INVALID)?;
        let affected=tx.execute(
            "INSERT INTO links(id,url,meta,starred,saved,status,note,edited,cover,collection_id,health,checked_at)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?) ON CONFLICT(url) DO NOTHING",
            params![
                original_id, self.data.url, json(data.as_ref())?, self.starred,
                self.saved, self.status, self.note, self.edited, cover, folder,
                self.health, self.checked_at
            ],
        ).map_err(db_error)?;
        if affected == 0 {
            return Ok(None);
        }
        let id = tx.last_insert_rowid();
        if self.summary.is_some() {
            tx.execute(
                "INSERT INTO summaries(link_id,summary,model,source,running) VALUES(?,?,?,?,0)",
                params![id, self.summary, self.model, self.source],
            )
            .map_err(db_error)?;
        }
        Ok(Some(id))
    }
}

impl Archive {
    pub fn counts(&self) -> (usize, usize) {
        (self.items.len(), self.collections.len())
    }
    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        let file = File::open(path).map_err(|_| FILE_ERROR)?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err(INVALID.into());
        }
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| FILE_ERROR)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("备份文件超过 256 MB".into());
        }
        let mut doc: Archive = serde_json::from_slice(&bytes).map_err(|_| INVALID)?;
        drop(bytes);
        if doc.format != FORMAT || doc.version != 1 || doc.created > 253402300799 {
            return Err(INVALID.into());
        }
        validate_tree(&doc.collections)?;
        let names = if let Some(catalog) = &doc.categories {
            catalog.validate().map_err(|_| INVALID)?;
            Some(catalog.names.iter().collect::<HashSet<_>>())
        } else {
            None
        };
        let ids: HashSet<_> = doc.collections.iter().map(|c| c.id).collect();
        let mut urls = HashSet::new();
        for item in &mut doc.items {
            item.validate()?;
            if let Some(allowed) = &names {
                if !allowed.contains(&item.data.category) {
                    return Err(INVALID.into());
                }
            } else {
                item.data.category = category::legacy_name(&item.data.category);
            }
            item.data.url = hamster_extract::identify(&item.data.url)?.url;
            if !urls.insert(item.data.url.clone())
                || item.collection_id.is_some_and(|id| !ids.contains(&id))
            {
                return Err(INVALID.into());
            }
        }
        // Old files stored bookmarks in ascending ID order, while the
        // original sidebar discovered custom names newest first.
        doc.categories.get_or_insert_with(|| {
            Catalog::legacy(
                doc.items
                    .iter()
                    .rev()
                    .map(|item| item.data.category.clone()),
            )
        });
        Ok(doc)
    }

    // Local order, classifier mappings and existing preferences win a merge.
    // Only append new names, including intentionally empty custom categories.
    fn restore_categories(
        &self,
        tx: &Connection,
        replace: bool,
    ) -> Result<HashMap<String, String>> {
        let incoming = self.categories.as_ref().ok_or(INVALID)?;
        if replace {
            category::write(tx, incoming)?;
            return Ok(HashMap::new());
        }
        let mut current = category::read(tx)?;
        let names: HashSet<_> = current.names.iter().collect();
        let mut added = Vec::new();
        let mut remap = HashMap::new();
        for name in &incoming.names {
            if names.contains(name) {
                continue;
            }
            if current.rules.contains_key(name) {
                remap.insert(name.clone(), current.existing(name));
            } else {
                added.push(name.clone());
            }
        }
        if !added.is_empty() {
            let new_names: HashSet<_> = added.iter().collect();
            current.preferred.extend(
                incoming
                    .preferred
                    .iter()
                    .filter(|name| new_names.contains(*name))
                    .cloned(),
            );
            current.names.extend(added);
            category::write(tx, &current)?;
        }
        Ok(remap)
    }
}

// Write rows incrementally to a private temporary file in the destination
// directory. On an out-of-space error or interrupted write the old file survives.
fn export(db: &Connection, path: &Path, html: bool) -> Result<()> {
    let dir = path.parent().ok_or(FILE_ERROR)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|_| FILE_ERROR)?;
    {
        let mut file = BufWriter::new(tmp.as_file_mut());
        if html {
            writeln!(
                file,
                r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>CyberHamster</TITLE><H1>CyberHamster</H1>
<DL><p>"#
            )
            .map_err(|_| FILE_ERROR)?;
            let mut stmt = db
                .prepare(&format!("{SELECT} ORDER BY id"))
                .map_err(db_error)?;
            for row in stmt.query_map([], decode).map_err(db_error)? {
                let b = row.map_err(db_error)?;
                let escape = |s: &str| {
                    s.replace('&', "&amp;")
                        .replace('<', "&lt;")
                        .replace('>', "&gt;")
                        .replace('"', "&quot;")
                };
                writeln!(
                    file,
                    r#"<DT><A HREF="{}" ADD_DATE="{}">{}</A>"#,
                    escape(&b.data.url),
                    b.saved,
                    escape(&b.data.title)
                )
                .map_err(|_| FILE_ERROR)?;
            }
            writeln!(file, "</DL><p>").map_err(|_| FILE_ERROR)?;
        } else {
            write!(
                file,
                r#"{{"format":"{FORMAT}","version":1,"created":{},"collections":{},"categories":{},"items":["#,
                now(),
                json(&folders(db)?)?,
                json(&category::read(db)?)?
            )
            .map_err(|_| FILE_ERROR)?;
            let mut stmt = db
                .prepare(&format!("{} ORDER BY id", record_sql()))
                .map_err(db_error)?;
            for (i, row) in stmt.query_map([], record).map_err(db_error)?.enumerate() {
                if i > 0 {
                    file.write_all(b",").map_err(|_| FILE_ERROR)?;
                }
                serde_json::to_writer(&mut file, &row.map_err(db_error)?)
                    .map_err(|_| FILE_ERROR)?;
            }
            file.write_all(b"]}").map_err(|_| FILE_ERROR)?;
        }
        file.flush().map_err(|_| FILE_ERROR)?;
    }
    let f = tmp.as_file();
    if !html && f.metadata().map_err(|_| FILE_ERROR)?.len() > MAX_BYTES {
        return Err("备份超过 256 MB，未覆盖已有文件".into());
    }
    f.sync_all().map_err(|_| FILE_ERROR)?;
    tmp.persist(path).map_err(|_| FILE_ERROR)?;
    Ok(())
}

fn files(dir: &Path) -> Result<Vec<BackupFile>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    for entry in fs::read_dir(dir).map_err(|_| FILE_ERROR)? {
        let entry = entry.map_err(|_| FILE_ERROR)?;
        if !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".json")
            && let Some((prefix, number)) = stem.split_once('-')
            && matches!(prefix, "daily" | "before")
            && let Ok(time) = number.parse::<u64>()
        {
            list.push(BackupFile {
                name,
                time,
                size: entry.metadata().map_err(|_| FILE_ERROR)?.len(),
            });
        }
    }
    list.sort_by_key(|f| std::cmp::Reverse(f.time));
    Ok(list)
}
pub fn internal_path(dir: &Path, name: &str) -> Result<PathBuf> {
    if !files(dir)?.iter().any(|f| f.name == name) {
        return Err("找不到这份备份".into());
    }
    Ok(dir.join(name))
}

fn snapshot(db: &Connection, dir: &Path, kind: &str) -> Result<()> {
    fs::create_dir_all(dir).map_err(|_| FILE_ERROR)?;
    let mut stamp = now();
    while dir.join(format!("{kind}-{stamp}.json")).exists() {
        stamp += 1;
    }
    export(db, &dir.join(format!("{kind}-{stamp}.json")), false)?;
    for file in files(dir)?
        .iter()
        .filter(|f| f.name.starts_with(kind))
        .skip(if kind == "daily" { 7 } else { 3 })
    {
        fs::remove_file(dir.join(&file.name)).map_err(|_| FILE_ERROR)?;
    }
    Ok(())
}

impl Library {
    pub fn export_file(&self, path: &Path, html: bool) -> Result<()> {
        if !path
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case(if html { "html" } else { "json" }))
        {
            return Err("请保留所选文件格式的扩展名".into());
        }
        export(&self.db()?.db, path, html)
    }

    pub fn backups(&self, dir: &Path) -> Result<Backups> {
        let enabled = self
            .db()?
            .query_row("SELECT enabled FROM backup_options WHERE id=1", [], |r| {
                r.get(0)
            })
            .map_err(db_error)?;
        Ok(Backups {
            enabled,
            files: files(dir)?,
        })
    }

    pub fn daily(&self, dir: &Path, set: Option<bool>) -> Result<()> {
        let db = self.db()?;
        let enabled = set.unwrap_or(
            db.query_row("SELECT enabled FROM backup_options WHERE id=1", [], |r| {
                r.get::<_, bool>(0)
            })
            .map_err(db_error)?,
        );
        if enabled
            && (db
                .query_row("SELECT EXISTS(SELECT 1 FROM links)", [], |r| {
                    r.get::<_, bool>(0)
                })
                .map_err(db_error)?
                || category::read(&db)? != Catalog::legacy([]))
            && !files(dir)?
                .iter()
                .any(|f| f.name.starts_with("daily-") && now().saturating_sub(f.time) < 86_400)
        {
            snapshot(&db, dir, "daily")?;
        }
        if let Some(value) = set {
            db.execute("UPDATE backup_options SET enabled=? WHERE id=1", [value])
                .map_err(db_error)?;
        }
        Ok(())
    }

    pub fn restore(&self, doc: &Archive, replace: bool, dir: &Path) -> Result<usize> {
        let mut db = self.db()?;
        if replace {
            if !db.jobs.is_empty() {
                return Err("有任务仍在运行，请等待完成后再还原".into());
            }
            snapshot(&db, dir, "before")?;
        }
        let tx = db.db.transaction().map_err(db_error)?;
        let remap = doc.restore_categories(&tx, replace)?;
        if replace {
            tx.execute("DELETE FROM links", []).map_err(db_error)?;
            // Delete leaves first to respect RESTRICT without flattening equal names.
            for _ in 0..6 {
                let count = tx
                    .execute(
                        "DELETE FROM collections WHERE id NOT IN
                     (SELECT parent FROM collections WHERE parent IS NOT NULL)",
                        [],
                    )
                    .map_err(db_error)?;
                if count == 0 {
                    break;
                }
            }
        }
        let mut mapped = HashMap::new();
        for _ in 0..6 {
            for collection in &doc.collections {
                if mapped.contains_key(&collection.id) {
                    continue;
                }
                let parent = match collection.parent {
                    None => None,
                    Some(id) => match mapped.get(&id) {
                        Some(&new) => Some(new),
                        None => continue,
                    },
                };
                let next = if let Some(id) = tx
                    .query_row(
                        "SELECT id FROM collections WHERE parent IS ? AND name=? COLLATE NOCASE",
                        params![parent, collection.name],
                        |r| r.get::<_, i64>(0),
                    )
                    .optional()
                    .map_err(db_error)?
                {
                    id
                } else {
                    tx.execute(
                        "INSERT INTO collections(name,parent) VALUES(?,?)",
                        params![collection.name, parent],
                    )
                    .map_err(db_error)?;
                    tx.last_insert_rowid()
                };
                mapped.insert(collection.id, next);
            }
        }
        validate_tree(&folders(&tx)?)?;
        let mut added = 0;
        for item in &doc.items {
            let folder = item
                .collection_id
                .map(|id| mapped.get(&id).copied().ok_or(INVALID))
                .transpose()?;
            let target = remap.get(&item.data.category).map(String::as_str);
            added += usize::from(item.insert(&tx, folder, None, target)?.is_some());
        }
        tx.commit().map_err(db_error)?;
        if replace {
            db.covers.clear();
            db.failures.clear();
        }
        Ok(added)
    }

    pub(super) fn archive_deleted(db: &mut State, ids: &[i64]) -> Result<()> {
        let tx = db.db.transaction().map_err(db_error)?;
        {
            let mut query = tx
                .prepare(&format!("{} WHERE id=?", record_sql()))
                .map_err(db_error)?;
            for id in ids {
                let row = query
                    .query_row([id], record)
                    .optional()
                    .map_err(db_error)?
                    .ok_or("这条收藏已删除")?;
                tx.execute(
                    "INSERT INTO trash(id,entry) VALUES(?,?)",
                    params![id, json(&row)?],
                )
                .map_err(db_error)?;
                tx.execute("DELETE FROM links WHERE id=?", [id])
                    .map_err(db_error)?;
            }
        }
        tx.commit().map_err(db_error)?;
        for &id in ids {
            for kind in [
                Work::Page,
                Work::Cover,
                Work::Summary,
                Work::Organize,
                Work::Health,
            ] {
                db.jobs.remove(&(id, kind));
                db.failures.remove(&(id, kind));
            }
            db.covers.remove(&id);
        }
        Ok(())
    }

    pub fn trash(&self) -> Result<Vec<TrashItem>> {
        let db = self.db()?;
        db.prepare(
            "SELECT id,deleted,json_extract(entry,'$.data.title'),json_extract(entry,'$.data.url')
                     FROM trash ORDER BY deleted DESC,id DESC",
        )
        .map_err(db_error)?
        .query_map([], |r| {
            Ok(TrashItem {
                id: r.get(0)?,
                deleted: r.get(1)?,
                title: r.get(2)?,
                url: r.get(3)?,
            })
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_error)
    }

    pub fn undo(&self, ids: &[i64], purge: bool) -> Result<usize> {
        let mut db = self.db()?;
        let tx = db.db.transaction().map_err(db_error)?;
        let catalog = (!purge).then(|| category::read(&tx)).transpose()?;
        let mut count = 0;
        for id in ids {
            if let Some(catalog) = &catalog {
                let raw = tx
                    .query_row("SELECT entry FROM trash WHERE id=?", [id], |r| {
                        r.get::<_, String>(0)
                    })
                    .optional()
                    .map_err(db_error)?;
                let Some(raw) = raw else {
                    continue;
                };
                let item: Record = serde_json::from_str(&raw).map_err(|_| INVALID)?;
                let folder = tx
                    .query_row(
                        "SELECT id FROM collections WHERE id=?",
                        [item.collection_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(db_error)?;
                // Trash outlives a full restore. Don't resurrect a category
                // absent from the restored library when undoing an old removal.
                let target = catalog.existing(&item.data.category);
                if item
                    .insert(&tx, folder, Some(*id), Some(&target))?
                    .is_none()
                {
                    continue;
                }
            }
            count += tx
                .execute("DELETE FROM trash WHERE id=?", [id])
                .map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn library() -> Library {
        Library::open(Path::new(":memory:")).unwrap()
    }

    fn add(db: &Library, url: &str, name: &str) -> i64 {
        let item = db
            .add(hamster_extract::identify(url).unwrap(), false)
            .unwrap()
            .item;
        db.edit(
            item.id,
            Edits {
                category: Some(name.into()),
                ..Default::default()
            },
        )
        .unwrap();
        item.id
    }

    fn custom(db: &Library) -> Catalog {
        let mut catalog = Catalog::legacy(["待整理".into()]);
        catalog.names.retain(|name| name != "开发技术");
        catalog.names.insert(0, "代码".into());
        catalog.preferred.insert(0, "代码".into());
        catalog.rules.insert("开发技术".into(), "代码".into());
        category::write(&db.db().unwrap(), &catalog).unwrap();
        catalog
    }

    #[test]
    fn daily_and_replacement_preserve_empty_categories_order_rules_and_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let db = library();
        db.daily(dir.path(), Some(true)).unwrap();
        assert!(files(dir.path()).unwrap().is_empty());
        let original = custom(&db);
        db.daily(dir.path(), None).unwrap();
        let path = dir.path().join(&files(dir.path()).unwrap()[0].name);
        let doc = Archive::read(&path).unwrap();
        assert_eq!(doc.categories.as_ref(), Some(&original));
        let merged = library();
        assert_eq!(merged.restore(&doc, false, dir.path()).unwrap(), 0);
        assert_eq!(
            merged.category_catalog().unwrap(),
            Catalog::legacy(["代码".into(), "待整理".into()])
        );
        let target = library();
        let id = add(&target, "https://example.com/one", "过期分类");
        target.remove(id).unwrap();
        target.restore(&doc, true, dir.path()).unwrap();
        assert_eq!(category::read(&target.db().unwrap()).unwrap(), original);
        assert_eq!(target.undo(&[id], false).unwrap(), 1);
        assert_eq!(target.get(id).unwrap().data.category, "未分类");
        assert_eq!(category::read(&target.db().unwrap()).unwrap(), original);
    }

    #[test]
    fn old_archive_uses_local_mappings_on_merge_and_infers_names_on_replace() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.json");
        let db = library();
        add(&db, "https://example.com/one", "开发技术");
        add(&db, "https://example.com/two", "论文");
        db.export_file(&path, false).unwrap();
        let mut raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        raw.as_object_mut().unwrap().remove("categories");
        raw["items"][1]["data"]["category"] = json!(" 论\n文 ");
        fs::write(&path, raw.to_string()).unwrap();
        let doc = Archive::read(&path).unwrap();
        let target = library();
        let mut expected = custom(&target);
        expected.names.push("论文".into());
        expected.preferred.push("论文".into());
        assert_eq!(target.restore(&doc, false, dir.path()).unwrap(), 2);
        assert_eq!(target.restore(&doc, false, dir.path()).unwrap(), 0);
        assert_eq!(category::read(&target.db().unwrap()).unwrap(), expected);
        let rows = target.list().unwrap();
        assert_eq!(rows[0].data.category, "论文");
        assert_eq!(rows[1].data.category, "代码");
        target.restore(&doc, true, dir.path()).unwrap();
        assert_eq!(target.list().unwrap()[1].data.category, "开发技术");
        assert_eq!(
            category::read(&target.db().unwrap()).unwrap(),
            Catalog::legacy(["论文".into()])
        );
    }

    #[test]
    fn invalid_catalog_and_missing_references_fail_during_preview() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("invalid.json");
        let db = library();
        add(&db, "https://example.com/", "论文");
        db.export_file(&path, false).unwrap();
        let raw: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        for (pointer, bad) in [
            ("/categories", Value::Null),
            ("/categories/names", json!([])),
            ("/categories/names/0", json!("")),
            ("/categories/names/0", json!("论文")),
            ("/categories/preferred", json!(["不存在"])),
            ("/categories/rules/开发技术", json!("不存在")),
            ("/items/0/data/category", json!("不存在")),
        ] {
            let mut value = raw.clone();
            *value.pointer_mut(pointer).unwrap() = bad;
            fs::write(&path, value.to_string()).unwrap();
            assert!(Archive::read(&path).is_err(), "accepted {pointer}");
        }
    }

    #[test]
    fn failed_item_insertion_rolls_back_catalog_for_both_restore_modes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("valid.json");
        let db = library();
        add(&db, "https://example.com/", "科研");
        db.export_file(&path, false).unwrap();
        let doc = Archive::read(&path).unwrap();
        let target = library();
        let original = custom(&target);
        target.db().unwrap().execute_batch(
            "CREATE TRIGGER refuse BEFORE INSERT ON links BEGIN SELECT RAISE(ABORT,'test'); END;",
        ).unwrap();
        for replace in [false, true] {
            assert!(target.restore(&doc, replace, dir.path()).is_err());
            assert_eq!(category::read(&target.db().unwrap()).unwrap(), original);
        }
    }
}
