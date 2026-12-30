//! A bookmark stores the visible category name. Keep a separate ordered catalog
//! so empty categories survive and the extractor's built-in rules follow edits.
use super::*;
use std::collections::{BTreeMap, HashSet};

const OTHER: &str = "未分类";
const BUILTINS: [&str; 7] = [
    "知识学习",
    "开发技术",
    "设计灵感",
    "影音娱乐",
    "阅读写作",
    "生活方式",
    "实用工具",
];
const INVALID: &str = "分类列表无效，请检查分类名称和顺序";
const MISSING: &str = "分类已变更，请重新选择";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub names: Vec<String>,
    pub preferred: Vec<String>,
    // Keys are original extractor outputs. Values are always terminal names,
    // even after several consecutive renames or merges.
    pub rules: BTreeMap<String, String>,
}

#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Operation {
    Create { name: String },
    Rename { name: String, to: String },
    Merge { name: String, to: String },
    Delete { name: String },
    Order { names: Vec<String> },
}

fn check_name(name: &str) -> Result<()> {
    if name.is_empty()
        || name != name.trim()
        || name.chars().count() > 32
        || name.contains(char::is_control)
    {
        return Err("分类名称请填写 1 到 32 个字，不能包含换行等控制字符".into());
    }
    Ok(())
}

impl Catalog {
    pub(crate) fn legacy(names: impl IntoIterator<Item = String>) -> Self {
        let mut catalog = Self {
            names: BUILTINS
                .into_iter()
                .chain([OTHER])
                .map(str::to_owned)
                .collect(),
            preferred: Vec::new(),
            rules: BUILTINS
                .into_iter()
                .map(|n| (n.to_owned(), n.to_owned()))
                .collect(),
        };
        let mut seen: HashSet<_> = catalog.names.iter().cloned().collect();
        for name in names {
            if seen.insert(name.clone()) {
                catalog.preferred.push(name.clone());
                catalog.names.push(name);
            }
        }
        catalog
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let mut names = HashSet::new();
        for name in &self.names {
            check_name(name)?;
            if !names.insert(name.as_str()) {
                return Err(INVALID.into());
            }
        }
        let mut preferred = HashSet::new();
        if !names.contains(OTHER)
            || self
                .preferred
                .iter()
                .any(|n| n == OTHER || !names.contains(n.as_str()) || !preferred.insert(n))
            || self.rules.len() != BUILTINS.len()
            || !BUILTINS.iter().all(|key| {
                self.rules
                    .get(*key)
                    .is_some_and(|to| names.contains(to.as_str()))
            })
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    // Used for existing saved records, where the user's exact name wins.
    pub(crate) fn existing(&self, name: &str) -> String {
        if self.names.iter().any(|n| n == name) {
            name.to_owned()
        } else {
            self.automatic(name)
        }
    }

    // Only run on fresh extractor output, never on a previously mapped name.
    pub(crate) fn automatic(&self, name: &str) -> String {
        self.rules
            .get(name)
            .cloned()
            .unwrap_or_else(|| OTHER.into())
    }

    fn check_new(&self, name: &str, except: Option<&str>) -> Result<()> {
        check_name(name)?;
        let folded = name.to_lowercase();
        if self
            .names
            .iter()
            .any(|n| Some(n.as_str()) != except && n.to_lowercase() == folded)
        {
            return Err("分类名称已存在，请换个名称或使用合并".into());
        }
        Ok(())
    }

    fn prefer(&mut self, name: &str) {
        if name != OTHER && !self.preferred.iter().any(|n| n == name) {
            self.preferred.push(name.to_owned());
        }
    }

    fn create(&mut self, name: &str) -> Result<()> {
        self.check_new(name, None)?;
        self.names.push(name.to_owned());
        self.prefer(name);
        // Recreating a deleted built-in can restore its old rule. Never
        // steal a rule from a category the user renamed or merged into.
        if let Some(target) = self.rules.get_mut(name)
            && target == OTHER
        {
            *target = name.to_owned();
        }
        Ok(())
    }

    fn replace(&mut self, db: &Connection, from: &str, to: &str, rename: bool) -> Result<()> {
        if from == OTHER {
            return Err("请保留「未分类」，用来接收没有分类的收藏".into());
        }
        let index = self.names.iter().position(|n| n == from).ok_or(MISSING)?;
        if rename {
            if from == to {
                return Ok(());
            }
            self.check_new(to, Some(from))?;
            self.names[index] = to.to_owned();
        } else {
            if from == to || !self.names.iter().any(|n| n == to) {
                return Err("请选择另一个已有分类".into());
            }
            self.names.remove(index);
        }
        self.preferred.retain(|n| n != from);
        self.prefer(to);
        for target in self.rules.values_mut().filter(|t| *t == from) {
            *target = to.to_owned();
        }
        // Only patch the name. Preserve manual/AI edit flags, notes, covers,
        // collection membership, and all unrelated data even on trashed rows.
        replace_rows(db, from, to)
    }

    fn apply(&mut self, db: &Connection, op: Operation) -> Result<()> {
        match op {
            Operation::Create { name } => self.create(name.trim()),
            Operation::Rename { name, to } => self.replace(db, &name, to.trim(), true),
            Operation::Merge { name, to } => self.replace(db, &name, &to, false),
            Operation::Delete { name } => self.replace(db, &name, OTHER, false),
            Operation::Order { names } => {
                let current: HashSet<_> = self.names.iter().collect();
                if names.len() != current.len() || !names.iter().all(|n| current.contains(n)) {
                    return Err(MISSING.into());
                }
                self.names = names;
                Ok(()) // write also checks for repeated names.
            }
        }
    }
}

fn replace_rows(db: &Connection, from: &str, to: &str) -> Result<()> {
    db.execute(
        "UPDATE links SET meta=json_set(meta,'$.category',?1)
                WHERE json_extract(meta,'$.category')=?2",
        params![to, from],
    )
    .map_err(db_error)?;
    db.execute(
        "UPDATE trash SET entry=json_set(entry,'$.data.category',?1)
                WHERE json_extract(entry,'$.data.category')=?2",
        params![to, from],
    )
    .map_err(db_error)?;
    Ok(())
}

// Older clients accepted pasted control characters. Keep those bookmarks.
pub(super) fn legacy_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !c.is_control()).take(32).collect();
    let label = cleaned.trim();
    if label.is_empty() { OTHER } else { label }.to_owned()
}

pub(super) fn init(db: &Connection) -> Result<()> {
    let tx = db.unchecked_transaction().map_err(db_error)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS category_catalog(
        id INTEGER PRIMARY KEY CHECK(id=1), catalog TEXT NOT NULL
    )",
    )
    .map_err(db_error)?;
    if !tx
        .query_row("SELECT EXISTS(SELECT 1 FROM category_catalog)", [], |r| {
            r.get::<_, bool>(0)
        })
        .map_err(db_error)?
    {
        // Preserve the order of the old sidebar (most recent bookmarks first).
        let mut q = tx.prepare("SELECT name FROM (
                SELECT json_extract(meta,'$.category') AS name, id, 0 AS removed
                FROM links WHERE json_valid(meta)
                UNION ALL
                SELECT json_extract(entry,'$.data.category'), id, 1 FROM trash WHERE json_valid(entry)
            ) WHERE typeof(name)='text' GROUP BY name ORDER BY min(removed), max(id) DESC").map_err(db_error)?;
        let legacy = q
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(db_error)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_error)?;
        let mut names = Vec::new();
        for name in legacy {
            let label = legacy_name(&name);
            if name != label {
                replace_rows(&tx, &name, &label)?;
            }
            names.push(label);
        }
        write(&tx, &Catalog::legacy(names))?;
    }
    tx.commit().map_err(db_error)
}

pub(crate) fn read(db: &Connection) -> Result<Catalog> {
    let raw: String = db
        .query_row("SELECT catalog FROM category_catalog WHERE id=1", [], |r| {
            r.get(0)
        })
        .map_err(db_error)?;
    serde_json::from_str(&raw).map_err(|_| INVALID.into())
}

pub(crate) fn write(db: &Connection, catalog: &Catalog) -> Result<()> {
    catalog.validate()?;
    db.execute("INSERT INTO category_catalog VALUES(1,?) ON CONFLICT(id) DO UPDATE SET catalog=excluded.catalog",
        [json(catalog)?]).map_err(db_error)?;
    Ok(())
}

// Manual edits may create a category by typing its name. The caller holds
// the same transaction as the subsequent bookmark update.
pub(super) fn ensure(db: &Connection, name: &str) -> Result<()> {
    let mut catalog = read(db)?;
    if !catalog.names.iter().any(|n| n == name) {
        catalog.create(name)?;
        write(db, &catalog)?;
    }
    Ok(())
}

impl Library {
    pub fn category_catalog(&self) -> Result<Catalog> {
        read(&self.db()?.db)
    }

    pub fn change_category(&self, op: Operation) -> Result<(Vec<String>, Vec<i64>)> {
        let mut db = self.db()?;
        let tx = db.db.transaction().map_err(db_error)?;
        let mut catalog = read(&tx)?;
        catalog.apply(&tx, op)?;
        write(&tx, &catalog)?;
        tx.commit().map_err(db_error)?;
        // Drop old authorizations only after a successful commit. A late
        // response cannot bring a merged/deleted category back.
        let cancelled = db.cancel(|(_, kind), _| *kind == Work::Organize);
        Ok((catalog.names, cancelled))
    }
}

#[cfg(test)]
mod tests {
    use super::{Operation::*, *};
    use crate::store::group::{Bulk, LinkDraft};
    use hamster_extract::identify;

    fn library() -> Library {
        Library::open(Path::new(":memory:")).unwrap()
    }

    fn add(db: &Library, slug: &str) -> i64 {
        db.add(
            identify(&format!("https://github.com/demo/{slug}")).unwrap(),
            false,
        )
        .unwrap()
        .item
        .id
    }

    fn create(name: &str) -> Operation {
        Create { name: name.into() }
    }
    fn rename(name: &str, to: &str) -> Operation {
        Rename {
            name: name.into(),
            to: to.into(),
        }
    }
    fn merge(name: &str, to: &str) -> Operation {
        Merge {
            name: name.into(),
            to: to.into(),
        }
    }
    fn delete(name: &str) -> Operation {
        Delete { name: name.into() }
    }

    #[test]
    fn upgrades_legacy_names_once_including_trash_and_persists_order_and_empty_categories() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite3");
        let db = Library::open(&path).unwrap();
        let id = add(&db, "history");
        let trash = add(&db, "trash");
        for (id, name) in [(id, "我的分类"), (trash, "旧分类")] {
            db.edit(
                id,
                Edits {
                    category: Some(name.into()),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        db.remove(trash).unwrap();
        db.db()
            .unwrap()
            .execute_batch("DROP TABLE category_catalog")
            .unwrap();
        drop(db);
        let db = Library::open(&path).unwrap();
        let cat = db.category_catalog().unwrap();
        assert_eq!(cat.preferred, ["我的分类", "旧分类"]);
        let (mut names, _) = db.change_category(create("  空分类 ")).unwrap();
        names.rotate_right(1);
        db.change_category(Order {
            names: names.clone(),
        })
        .unwrap();
        drop(db);
        let db = Library::open(&path).unwrap();
        assert_eq!(db.category_catalog().unwrap().names, names);
        assert_eq!(db.undo(&[trash], false).unwrap(), 1);
        assert_eq!(db.get(trash).unwrap().data.category, "旧分类");
        assert_eq!(db.get(id).unwrap().data.category, "我的分类");
    }

    #[test]
    fn rename_merge_and_delete_preserve_links_and_follow_rules_across_all_inputs() {
        let db = library();
        let folder = db.set_collection(None, "计划".into(), None).unwrap();
        let added = db
            .add_in(
                identify("https://github.com/demo/main").unwrap(),
                true,
                Some(folder),
            )
            .unwrap();
        let id = added.item.id;
        db.edit(
            id,
            Edits {
                note: Some("笔记".into()),
                tags: Some(vec!["实验".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        db.set_star(id, true).unwrap();
        let gone = add(&db, "trash");
        db.remove(gone).unwrap();
        db.change_category(rename("开发技术", "代码")).unwrap();
        db.change_category(create("开源项目")).unwrap();
        db.change_category(merge("代码", "开源项目")).unwrap();
        db.finish(
            added.page.as_ref().unwrap(),
            Some(identify("https://github.com/demo/main").unwrap()),
            true,
        )
        .unwrap();
        let item = db.get(id).unwrap();
        assert_eq!(item.data.category, "开源项目");
        assert_eq!(item.note, "笔记");
        assert_eq!(item.data.tags, ["实验"]);
        assert!(item.starred);
        assert_eq!(item.collection_id, Some(folder));
        assert_eq!(item.custom_fields, 4);
        db.undo(&[gone], false).unwrap();
        assert_eq!(db.get(gone).unwrap().data.category, "开源项目");
        let draft = LinkDraft {
            url: "https://github.com/demo/import".into(),
            title: String::new(),
            note: String::new(),
        };
        assert_eq!(
            db.preview_links(vec![draft.clone()]).unwrap()[0].category,
            "开源项目"
        );
        db.add_batch(vec![draft], None, false).unwrap();
        db.browser_save("https://github.com/demo/browser".into(), "源码".into())
            .unwrap();
        assert!(
            db.list()
                .unwrap()
                .iter()
                .all(|i| i.data.category == "开源项目")
        );
        db.remove(gone).unwrap();
        db.change_category(delete("开源项目")).unwrap();
        db.undo(&[gone], false).unwrap();
        add(&db, "later");
        assert_eq!(db.list().unwrap().len(), 5);
        assert!(db.list().unwrap().iter().all(|i| i.data.category == OTHER));
        let catalog = db.category_catalog().unwrap();
        assert!(catalog.preferred.is_empty());
        assert_eq!(catalog.automatic("开发技术"), OTHER);
        db.change_category(create("开发技术")).unwrap();
        assert_eq!(db.get(add(&db, "again")).unwrap().data.category, "开发技术");
    }

    #[test]
    fn rejects_stale_orders_duplicate_invalid_and_protected_names_without_partial_writes() {
        let db = library();
        db.change_category(create("AI")).unwrap();
        let before = db.category_catalog().unwrap();
        let mut repeated = before.names.clone();
        repeated[0] = repeated[1].clone();
        for op in [
            create(" "),
            create(" ai "),
            create("a\nb"),
            create(&"文".repeat(33)),
            rename("AI", "知识学习"),
            rename("no", "n"),
            delete(OTHER),
            merge(OTHER, "AI"),
            rename(OTHER, "兜底"),
            merge("AI", "AI"),
            merge("AI", "不存在"),
            Order {
                names: vec!["AI".into()],
            },
            Order { names: repeated },
        ] {
            assert!(db.change_category(op).is_err());
            assert_eq!(db.category_catalog().unwrap(), before);
        }
        db.change_category(rename("AI", "Ai")).unwrap();
        assert!(
            db.category_catalog()
                .unwrap()
                .preferred
                .contains(&"Ai".into())
        );
    }

    #[test]
    fn failed_mutation_rolls_back_rows_and_only_committed_changes_cancel_ai_jobs() {
        let db = library();
        let id = add(&db, "stale");
        let task = db.begin_organize(id, None, true).unwrap();
        db.db()
            .unwrap()
            .execute_batch(
                "CREATE TEMP TRIGGER fail_save BEFORE UPDATE ON category_catalog
            BEGIN SELECT RAISE(ABORT, 'simulated error'); END;",
            )
            .unwrap();
        assert!(db.change_category(rename("开发技术", "代码")).is_err());
        assert!(!task.cancelled());
        assert_eq!(db.get(id).unwrap().data.category, "开发技术");
        db.db()
            .unwrap()
            .execute_batch("DROP TRIGGER fail_save")
            .unwrap();
        let (_, cancelled) = db.change_category(rename("开发技术", "代码")).unwrap();
        assert!(task.cancelled());
        assert_eq!(cancelled, [id]);
        assert!(db.finish_organize(&task, Err("late".into()), true).is_err());
        assert_eq!(db.get(id).unwrap().data.category, "代码");
    }

    #[test]
    fn manual_categories_are_registered_in_the_same_transaction_and_survive_emptying() {
        let db = library();
        let id = add(&db, "manual");
        let op = || Bulk::Category {
            name: "论文".into(),
        };
        assert!(db.bulk(vec![id, id + 1], op()).is_err());
        assert!(db.category_catalog().unwrap().preferred.is_empty());
        db.bulk(vec![id], op()).unwrap();
        let (_, page) = db.retry(id).unwrap();
        db.finish(
            &page,
            Some(identify("https://github.com/demo/manual").unwrap()),
            false,
        )
        .unwrap();
        assert_eq!(db.get(id).unwrap().data.category, "论文");
        db.edit(
            id,
            Edits {
                category: Some("会议".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let cat = db.category_catalog().unwrap();
        assert_eq!(cat.preferred, ["论文", "会议"]);
        assert_eq!(db.get(id).unwrap().custom_fields, 2);
    }
}
