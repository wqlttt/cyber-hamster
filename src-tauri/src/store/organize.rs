use super::*;
use crate::messages::organize::Suggestion;

impl Library {
    pub fn begin_organize(&self, id: i64, page: Option<&Task>, apply: bool) -> Result<Task> {
        let mut db = self.db()?;
        if !db.online()?
            || page.is_some_and(|t| t.id != id || t.kind != Work::Page || t.cancelled())
        {
            return Err("联网已关闭或任务已取消".into());
        }
        let item = find(&db, id)?;
        if apply && item.custom_fields == 7 {
            return Err("标题、分类和标签均已手动编辑，跳过此条".into());
        }
        if db.jobs.contains_key(&(id, Work::Organize)) {
            return Err("正在整理，请稍候".into());
        }
        if page.is_none() && db.jobs.contains_key(&(id, Work::Page)) {
            return Err("请等待网页解析完成".into());
        }
        Ok(db.start(id, Work::Organize, page.is_some()))
    }

    pub fn finish_organize(
        &self,
        task: &Task,
        result: Result<Suggestion>,
        apply: bool,
    ) -> Result<Suggestion> {
        let mut db = self.db()?;
        if task.cancelled() {
            return Err("内容或配置已改变，整理已取消".into());
        }
        let result = result.and_then(|suggestion| {
            if !category::read(&db)?.names.contains(&suggestion.category) {
                return Err("分类已改变，请重新整理".into());
            }
            if apply {
                let item = find(&db, task.id)?;
                let mut data = item.data;
                let fields = 7 & !item.custom_fields;
                if fields & 1 != 0 {
                    data.title.clone_from(&suggestion.title);
                }
                if fields & 2 != 0 {
                    data.category.clone_from(&suggestion.category);
                }
                if fields & 4 != 0 {
                    data.tags.clone_from(&suggestion.tags);
                }
                // Bits 0..2 indicate human edits, 3..4 video edits and 5..7 AI
                // values. Re-running the model may only replace its own work.
                db.execute(
                    "UPDATE links SET meta=?,edited=(edited|?) WHERE id=?",
                    params![json(&data)?, fields << 5, task.id],
                )
                .map_err(db_error)?;
            }
            Ok(suggestion)
        });
        db.jobs.remove(&(task.id, Work::Organize));
        if let Err(err) = &result {
            db.failures.insert((task.id, Work::Organize), err.clone());
        }
        result
    }
}

#[test]
fn organization_rejects_stale_names_and_preserves_hand_picked_categories() {
    let db = Library::open(Path::new(":memory:")).unwrap();
    let id = db
        .add(
            hamster_extract::identify("https://example.org").unwrap(),
            false,
        )
        .unwrap()
        .item
        .id;
    db.edit(
        id,
        Edits {
            category: Some("我的文献".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let task = db.begin_organize(id, None, true).unwrap();
    let mut suggestion = Suggestion {
        title: "示例标题".into(),
        category: "已删除的分类".into(),
        tags: vec!["参考".into()],
    };
    assert!(
        db.finish_organize(&task, Ok(suggestion.clone()), true)
            .is_err()
    );
    assert_ne!(db.get(id).unwrap().data.title, suggestion.title);
    let task = db.begin_organize(id, None, true).unwrap();
    suggestion.category = "开发技术".into();
    db.finish_organize(&task, Ok(suggestion.clone()), true)
        .unwrap();
    let saved = db.get(id).unwrap();
    assert_eq!(saved.data.category, "我的文献");
    assert_eq!(saved.data.title, suggestion.title);
}
