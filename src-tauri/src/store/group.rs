//! Collection membership is orthogonal to automatic categories. Group writes
//! commit before changing any in-memory job handles.
use super::*;
use std::collections::HashSet;

pub(super) fn migrate(db: &Connection) -> Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS collections(
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            parent INTEGER REFERENCES collections(id) ON DELETE RESTRICT
        );
        CREATE UNIQUE INDEX IF NOT EXISTS sibling_name ON collections(ifnull(parent,0),name COLLATE NOCASE);
        CREATE TABLE IF NOT EXISTS trash(
            id INTEGER PRIMARY KEY, deleted INTEGER NOT NULL DEFAULT(unixepoch()), entry TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS backup_options(id INTEGER PRIMARY KEY CHECK(id=1), enabled INTEGER NOT NULL);
        INSERT OR IGNORE INTO backup_options VALUES(1,0);"
    ).map_err(db_error)?;
    for (column, sql) in [
        (
            "collection_id",
            "ALTER TABLE links ADD COLUMN collection_id INTEGER REFERENCES collections(id) ON DELETE SET NULL",
        ),
        ("health", "ALTER TABLE links ADD COLUMN health TEXT"),
        (
            "checked_at",
            "ALTER TABLE links ADD COLUMN checked_at INTEGER",
        ),
    ] {
        if !db.column_exists(None, "links", column).map_err(db_error)? {
            db.execute_batch(sql).map_err(db_error)?;
        }
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub parent: Option<i64>,
}

pub(super) fn folders(db: &Connection) -> Result<Vec<Collection>> {
    db.prepare("SELECT id,name,parent FROM collections ORDER BY id")
        .map_err(db_error)?
        .query_map([], |row| {
            Ok(Collection {
                id: row.get(0)?,
                name: row.get(1)?,
                parent: row.get(2)?,
            })
        })
        .map_err(db_error)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_error)
}

pub(super) fn validate_tree(items: &[Collection]) -> Result<()> {
    let by_id: HashMap<_, _> = items.iter().map(|c| (c.id, c)).collect();
    let mut siblings = HashSet::new();
    if items.len() != by_id.len() || items.len() > 5000 {
        return Err("收藏集数量或编号无效".into());
    }
    for folder in items {
        if folder.id <= 0
            || folder.name.trim().is_empty()
            || folder.name != folder.name.trim()
            || folder.name.contains(char::is_control)
            || folder.name.chars().count() > 40
        {
            return Err("收藏集名称请填写 1 到 40 个字".into());
        }
        if !siblings.insert((folder.parent, folder.name.to_lowercase())) {
            return Err("同一层级已有这个收藏集".into());
        }
        let mut parent = folder.parent;
        let mut depth = 1;
        while let Some(id) = parent {
            if id == folder.id || depth >= 6 {
                return Err("不能移入自身或子集，收藏集最多 6 层".into());
            }
            parent = by_id.get(&id).ok_or("找不到上级收藏集")?.parent;
            depth += 1;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Bulk {
    Category { name: String },
    Collection { id: Option<i64> },
    Tags { mode: String, tags: Vec<String> },
    Star { value: bool },
    Delete,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct LinkDraft {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub note: String,
}

#[derive(Serialize)]
pub struct Preview {
    #[serde(flatten)]
    pub draft: LinkDraft,
    pub category: String,
    pub issue: Option<String>,
}

fn clean_draft(draft: &mut LinkDraft) -> Result<Metadata> {
    let mut data = hamster_extract::identify(&draft.url)?;
    draft.url = data.url.clone();
    draft.title = draft.title.trim().to_string();
    draft.note = draft.note.trim().to_string();
    if draft.title.chars().count() > 500 || draft.note.chars().count() > 5000 {
        return Err("标题或备注过长".into());
    }
    if !draft.title.is_empty() {
        data.title.clone_from(&draft.title);
    }
    Ok(data)
}

/// Share the offline insert and duplicate policy with the browser's single-page save.
pub(super) fn insert_draft(
    tx: &Connection,
    catalog: &category::Catalog,
    mut draft: LinkDraft,
    folder: Option<i64>,
) -> Result<(String, bool)> {
    let mut data = clean_draft(&mut draft)?;
    data.category = catalog.automatic(&data.category);
    let added = tx
        .execute(
            "INSERT INTO links(url,meta,status,note,edited,collection_id)
             VALUES(?,?,'local',?,?,?) ON CONFLICT(url) DO NOTHING",
            params![
                data.url,
                json(&data)?,
                draft.note,
                i32::from(!draft.title.is_empty()),
                folder
            ],
        )
        .map_err(db_error)?;
    Ok((data.url, added > 0))
}

fn validate_size(n: usize) -> Result<()> {
    if n == 0 || n > 2000 {
        return Err("每次请处理 1 到 2000 个链接".into());
    }
    Ok(())
}

pub(super) fn check_collection(db: &Connection, id: Option<i64>) -> Result<()> {
    if let Some(id) = id
        && !db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM collections WHERE id=?)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
    {
        return Err("收藏集已不存在，请重新选择".into());
    }
    Ok(())
}

impl Library {
    pub fn collections(&self) -> Result<Vec<Collection>> {
        folders(&self.db()?.db)
    }
    pub fn set_collection(
        &self,
        id: Option<i64>,
        name: String,
        parent: Option<i64>,
    ) -> Result<i64> {
        let db = self.db()?;
        let mut tree = folders(&db)?;
        let name = name.trim().to_owned();
        if let Some(id) = id {
            let current = tree.iter_mut().find(|f| f.id == id).ok_or("收藏集不存在")?;
            current.name.clone_from(&name);
            current.parent = parent;
            validate_tree(&tree)?;
            db.execute(
                "UPDATE collections SET name=?,parent=? WHERE id=?",
                params![name, parent, id],
            )
            .map_err(db_error)?;
            Ok(id)
        } else {
            tree.push(Collection {
                id: tree.last().map_or(1, |c| c.id + 1),
                name: name.clone(),
                parent,
            });
            validate_tree(&tree)?;
            db.execute(
                "INSERT INTO collections(name,parent) VALUES(?,?)",
                params![name, parent],
            )
            .map_err(db_error)?;
            Ok(db.last_insert_rowid())
        }
    }
    pub fn drop_collection(&self, id: i64) -> Result<()> {
        let db = self.db()?;
        check_collection(&db, Some(id))?;
        if db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM collections WHERE parent=?)",
                [id],
                |r| r.get::<_, bool>(0),
            )
            .map_err(db_error)?
        {
            return Err("请先移走下面的子收藏集".into());
        }
        db.execute("DELETE FROM collections WHERE id=?", [id])
            .map_err(db_error)?;
        Ok(())
    }

    pub fn bulk(&self, mut ids: Vec<i64>, operation: Bulk) -> Result<()> {
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            return Err("请先选择收藏".into());
        }
        let mut db = self.db()?;
        if matches!(operation, Bulk::Delete) {
            return Self::archive_deleted(&mut db, &ids);
        }
        let tx = db.db.transaction().map_err(db_error)?;
        if let Bulk::Collection { id } = operation {
            check_collection(&tx, id)?;
        }
        if let Bulk::Category { name } = &operation {
            // Validate and register a free-typed category once for the batch.
            category::ensure(&tx, name.trim())?;
        }
        let mut masks = Vec::new();
        for id in ids {
            let mut patch = Edits::default();
            match &operation {
                Bulk::Category { name } => patch.category = Some(name.clone()),
                Bulk::Tags { mode, tags } => {
                    let mut values = find(&tx, id)?.data.tags;
                    let incoming = tags
                        .iter()
                        .map(|s| s.trim().trim_start_matches('#').trim().to_owned())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>();
                    match mode.as_str() {
                        "add" => values.extend(incoming),
                        "remove" => values.retain(|t| !incoming.contains(t)),
                        "replace" => values = incoming,
                        _ => return Err("请选择标签操作".into()),
                    }
                    patch.tags = Some(values);
                }
                Bulk::Star { value } => {
                    if tx
                        .execute("UPDATE links SET starred=? WHERE id=?", params![value, id])
                        .map_err(db_error)?
                        == 0
                    {
                        return Err("有收藏已被删除".into());
                    }
                    continue;
                }
                Bulk::Collection { id: folder } => {
                    if tx
                        .execute(
                            "UPDATE links SET collection_id=? WHERE id=?",
                            params![folder, id],
                        )
                        .map_err(db_error)?
                        == 0
                    {
                        return Err("有收藏已被删除".into());
                    }
                    continue;
                }
                Bulk::Delete => unreachable!(),
            }
            masks.push((id, Self::apply_edit(&tx, id, patch)?));
        }
        tx.commit().map_err(db_error)?;
        for (id, mask) in masks {
            Self::invalidate_edit(&mut db, id, mask);
        }
        Ok(())
    }

    pub fn preview_links(&self, drafts: Vec<LinkDraft>) -> Result<Vec<Preview>> {
        validate_size(drafts.len())?;
        let db = self.db()?;
        let catalog = category::read(&db)?;
        let mut unique = HashSet::new();
        let mut present = db
            .prepare("SELECT EXISTS(SELECT 1 FROM links WHERE url=?)")
            .map_err(db_error)?;
        drafts
            .into_iter()
            .map(|mut draft| {
                let mut category = String::new();
                let issue = match clean_draft(&mut draft) {
                    Ok(data) => {
                        category = catalog.automatic(&data.category);
                        if !unique.insert(data.url.clone()) {
                            Some("本次重复".into())
                        } else if present
                            .query_row([data.url], |r| r.get::<_, bool>(0))
                            .map_err(db_error)?
                        {
                            Some("已收藏".into())
                        } else {
                            None
                        }
                    }
                    Err(err) => Some(err),
                };
                Ok(Preview {
                    draft,
                    issue,
                    category,
                })
            })
            .collect()
    }

    // Validate again after preview. Skip URL conflicts without touching existing
    // notes or scheduling a second network request. Nothing is sent to AI here.
    pub fn add_batch(
        &self,
        drafts: Vec<LinkDraft>,
        folder: Option<i64>,
        read_pages: bool,
    ) -> Result<Vec<(i64, String, Option<Task>)>> {
        validate_size(drafts.len())?;
        let mut db = self.db()?;
        let online = read_pages && db.online()?;
        let tx = db.db.transaction().map_err(db_error)?;
        check_collection(&tx, folder)?;
        let catalog = category::read(&tx)?;
        let mut created = Vec::new();
        for draft in drafts {
            let (url, added) = insert_draft(&tx, &catalog, draft, folder)?;
            if added {
                created.push((tx.last_insert_rowid(), url));
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(created
            .into_iter()
            .map(|(id, url)| (id, url, online.then(|| db.start(id, Work::Page, false))))
            .collect())
    }

    pub fn begin_check(&self, id: i64) -> Result<(String, Task)> {
        let mut db = self.db()?;
        if !db.online()? {
            return Err("请先开启联网解析".into());
        }
        let item = find(&db, id)?;
        if db.jobs.contains_key(&(id, Work::Health)) {
            return Err("该链接正在检查".into());
        }
        Ok((item.data.url, db.start(id, Work::Health, false)))
    }
    pub fn finish_check(&self, task: &Task, result: &str) -> Result<()> {
        let mut db = self.db()?;
        if task.cancelled() {
            return Err("检查已取消".into());
        }
        let written = db
            .execute(
                "UPDATE links SET health=?,checked_at=unixepoch() WHERE id=?",
                params![result, task.id],
            )
            .map(|_| ())
            .map_err(db_error);
        db.complete(task, written)
    }
}
