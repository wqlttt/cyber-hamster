use super::{
    archive::{Archive, internal_path},
    group::{Bulk, LinkDraft},
    *,
};
use crate::messages::{Summary, organize::Suggestion};
use std::fs;
use tempfile::tempdir;

fn library() -> Library {
    Library::open(Path::new(":memory:")).unwrap()
}
fn link(url: &str) -> LinkDraft {
    LinkDraft {
        url: url.into(),
        title: "Graphify".into(),
        note: "提取代码结构".into(),
    }
}
const URL: &str = "https://github.com/safishamsi/graphify";
const OTHER: &str = "https://www.apple.com/";

#[test]
fn preview_normalizes_before_dedup_and_transaction_never_overwrites() {
    let db = library();
    let data = vec![
        link(URL),
        link("https://GITHUB.COM:443/safishamsi/graphify"),
        link(OTHER),
        link("http://127.0.0.1/local"),
    ];
    let preview = db.preview_links(data.clone()).unwrap();
    assert_eq!(preview[0].category, "开发技术");
    assert_eq!(preview[1].issue.as_deref(), Some("本次重复"));
    assert!(preview[3].issue.is_some());
    assert!(db.add_batch(data.clone(), None, false).is_err());
    assert!(db.list().unwrap().is_empty());
    let added = db.add_batch(data[..3].to_vec(), None, true).unwrap();
    assert_eq!(added.len(), 2);
    let (id, _, page) = &added[0];
    let mut page_data = hamster_extract::identify(URL).unwrap();
    page_data.title = "网站标题".into();
    db.finish(page.as_ref().unwrap(), Some(page_data), false)
        .unwrap();
    assert_eq!(
        db.preview_links(vec![link(URL)]).unwrap()[0]
            .issue
            .as_deref(),
        Some("已收藏")
    );
    let mut replacement = link(URL);
    replacement.note = "旧备注应保留".into();
    assert!(
        db.add_batch(vec![replacement], None, true)
            .unwrap()
            .is_empty()
    );
    let item = db.get(*id).unwrap();
    assert_eq!(item.data.title, "Graphify");
    assert_eq!(item.note, "提取代码结构");
    assert!(!item.summarizing && !item.organizing);
    assert!(db.preview_links(vec![link(URL); 2001]).is_err());
}

#[test]
fn hierarchy_and_mass_edits_are_transactional() {
    let db = library();
    let root = db.set_collection(None, "项目".into(), None).unwrap();
    let sub = db.set_collection(None, "素材".into(), Some(root)).unwrap();
    assert!(db.set_collection(None, "素材".into(), Some(root)).is_err());
    assert!(
        db.set_collection(Some(root), "项目".into(), Some(sub))
            .is_err()
    );
    assert!(db.drop_collection(root).is_err());
    let rows = db
        .add_batch(vec![link(URL), link(OTHER)], Some(sub), false)
        .unwrap();
    let ids: Vec<_> = rows.iter().map(|r| r.0).collect();
    let first = ids[0];
    let original = db.get(first).unwrap();
    assert!(
        db.bulk(
            vec![first, 987],
            Bulk::Category {
                name: "新分类".into()
            }
        )
        .is_err()
    );
    assert_eq!(db.get(first).unwrap().data.category, original.data.category);
    db.bulk(
        ids.clone(),
        Bulk::Category {
            name: "新分类".into(),
        },
    )
    .unwrap();
    for (mode, tags) in [
        ("replace", vec!["A", "B"]),
        ("add", vec!["#A", "C"]),
        ("remove", vec!["B"]),
    ] {
        db.bulk(
            ids.clone(),
            Bulk::Tags {
                mode: mode.into(),
                tags: tags.iter().map(|s| s.to_string()).collect(),
            },
        )
        .unwrap();
    }
    for item in db.list().unwrap() {
        assert_eq!(item.data.category, "新分类");
        assert_eq!(item.data.tags, ["A", "C"]);
        assert_eq!(item.collection_id, Some(sub));
    }
    db.drop_collection(sub).unwrap();
    assert_eq!(db.get(first).unwrap().collection_id, None);
    assert!(db.bulk(vec![first, 987], Bulk::Delete).is_err());
    assert_eq!(db.list().unwrap().len(), 2);
    assert!(db.trash().unwrap().is_empty());
}

fn sample(db: &Library) -> (i64, Vec<u8>) {
    let root = db.set_collection(None, "项目".into(), None).unwrap();
    let sub = db.set_collection(None, "资料".into(), Some(root)).unwrap();
    let added = db
        .add_batch(
            vec![link("https://v.douyin.com/iAbcd12/")],
            Some(sub),
            false,
        )
        .unwrap();
    let id = added[0].0;
    db.edit(
        id,
        Edits {
            caption: Some("这是视频文案".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let summary = db.begin_summary(id, None).unwrap();
    db.finish_summary(
        &summary,
        "test",
        Ok(Summary {
            text: "AI 提要".into(),
            source: "video",
        }),
    )
    .unwrap();
    db.set_star(id, true).unwrap();
    db.finish_check(&db.begin_check(id).unwrap().1, "restricted")
        .unwrap();
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new(&mut bytes)
        .encode_image(&image::RgbImage::new(100, 120))
        .unwrap();
    db.attach_cover(id, bytes.clone()).unwrap();
    (id, bytes)
}
fn verify(db: &Library, id: i64, cover: &[u8]) {
    let b = db.get(id).unwrap();
    assert_eq!(
        b.data.video.unwrap().caption.as_deref(),
        Some("这是视频文案")
    );
    assert!(b.starred && b.custom_caption && b.custom_cover && !b.summarizing);
    assert_eq!(b.summary.as_deref(), Some("AI 提要"));
    assert_eq!(b.summary_source.as_deref(), Some("video"));
    assert_eq!(b.health.as_deref(), Some("restricted"));
    assert!(b.checked_at.is_some());
    assert_eq!(b.note, "提取代码结构");
    assert_eq!(db.cover(id).unwrap().unwrap(), cover);
    assert_eq!(b.collection_id, Some(db.collections().unwrap()[1].id));
}

#[test]
fn undo_survives_restart_without_resurrecting_cancelled_work_or_duplicating() {
    let dir = tempdir().unwrap();
    let file = dir.path().join("db.sqlite");
    let db = Library::open(&file).unwrap();
    let (id, cover) = sample(&db);
    let next = db.begin_summary(id, None).unwrap();
    let health = db.begin_check(id).unwrap().1;
    db.remove(id).unwrap();
    assert!(next.cancelled() && health.cancelled());
    assert!(db.get(id).is_err());
    drop(db);
    let db = Library::open(&file).unwrap();
    assert_eq!(db.trash().unwrap()[0].id, id);
    assert_eq!(db.undo(&[id], false).unwrap(), 1);
    verify(&db, id, &cover);
    let link = link(&db.get(id).unwrap().data.url);
    db.remove(id).unwrap();
    db.add_batch(vec![link], None, false).unwrap();
    assert_eq!(db.undo(&[id], false).unwrap(), 0);
    assert_eq!(db.trash().unwrap().len(), 1);
    assert_eq!(db.undo(&[id], true).unwrap(), 1);
    assert_eq!(db.list().unwrap().len(), 1);
}

#[test]
fn file_roundtrip_merge_replace_snapshot_and_malformed_backups() {
    let dir = tempdir().unwrap();
    let auto = dir.path().join("backups");
    let file = dir.path().join("library.json");
    let db = library();
    let (_, cover) = sample(&db);
    db.export_file(&file, false).unwrap();
    let doc = Archive::read(&file).unwrap();
    assert_eq!(doc.counts(), (1, 2));
    let dest = library();
    assert_eq!(dest.restore(&doc, false, &auto).unwrap(), 1);
    assert_eq!(dest.restore(&doc, false, &auto).unwrap(), 0);
    assert_eq!(dest.collections().unwrap().len(), 2);
    verify(&dest, dest.list().unwrap()[0].id, &cover);
    let extra = dest.add_batch(vec![link(URL)], None, true).unwrap();
    assert!(dest.restore(&doc, true, &auto).is_err());
    dest.finish(extra[0].2.as_ref().unwrap(), None, false)
        .unwrap();
    assert_eq!(dest.restore(&doc, true, &auto).unwrap(), 1);
    let id = dest.list().unwrap()[0].id;
    verify(&dest, id, &cover);
    let backups: Vec<_> = fs::read_dir(&auto).unwrap().collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        Archive::read(&backups[0].as_ref().unwrap().path())
            .unwrap()
            .counts(),
        (2, 2)
    );
    let raw = fs::read_to_string(&file).unwrap();
    assert!(!raw.contains("profiles") && !raw.contains("automatic") && !raw.contains("keychain"));
    for bad in [
        raw.replace("https://v.douyin.com/", "file:///"),
        raw.replace("\"version\":1", "\"version\":2"),
        raw.replace("\"parent\":null", "\"parent\":2"),
        raw.replace("\"cover\":\"", "\"cover\":\"!!"),
    ] {
        fs::write(&file, bad).unwrap();
        assert!(Archive::read(&file).is_err());
    }
    assert!(internal_path(&auto, "../library.json").is_err());
    assert!(
        dest.export_file(&dir.path().join("evil.sqlite3"), false)
            .is_err()
    );
    verify(&dest, id, &cover);
}

#[test]
fn daily_backup_is_opt_in_and_html_only_exports_links() {
    let dir = tempdir().unwrap();
    let db = library();
    let mut item = link(URL);
    item.title = "A&B<script>".into();
    db.add_batch(vec![item], None, false).unwrap();
    let path = dir.path();
    db.daily(path, None).unwrap();
    assert!(db.backups(path).unwrap().files.is_empty());
    for sec in 1..=8 {
        fs::write(path.join(format!("daily-{sec}.json")), "{}").unwrap();
    }
    fs::write(path.join("user-file.json"), "safe").unwrap();
    db.daily(path, Some(true)).unwrap();
    db.daily(path, None).unwrap();
    assert_eq!(db.backups(path).unwrap().files.len(), 7);
    assert!(db.backups(path).unwrap().enabled);
    assert!(path.join("user-file.json").exists());
    let html = path.join("links.html");
    db.export_file(&html, true).unwrap();
    let text = fs::read_to_string(html).unwrap();
    assert!(!text.contains("<script>") && !text.contains("提取代码结构"));
    assert_eq!(
        hamster_extract::bookmark_links(&text),
        [(URL.into(), "A&B<script>".into())]
    );
}

#[test]
fn ai_protects_manual_fields_and_respects_preview_cancellation_and_refresh() {
    let db = library();
    let rows = db.add_batch(vec![link(URL)], None, true).unwrap();
    let id = rows[0].0;
    let page = rows[0].2.as_ref().unwrap();
    let suggestion = Suggestion {
        title: "机器建议".into(),
        category: "设计灵感".into(),
        tags: vec!["知识图谱".into()],
    };
    let automatic = db.begin_organize(id, Some(page), true).unwrap();
    db.finish(page, None, false).unwrap();
    assert!(!automatic.cancelled());
    db.finish_organize(&automatic, Ok(suggestion.clone()), true)
        .unwrap();
    let (_, page) = db.retry(id).unwrap();
    db.finish(&page, Some(hamster_extract::identify(URL).unwrap()), false)
        .unwrap();
    let b = db.get(id).unwrap();
    assert_eq!(b.data.title, "Graphify");
    assert_eq!(b.data.tags, ["知识图谱"]);
    assert_eq!(b.custom_fields, 1);
    let preview = db.begin_organize(id, None, false).unwrap();
    db.finish_organize(
        &preview,
        Ok(Suggestion {
            category: "阅读写作".into(),
            ..suggestion.clone()
        }),
        false,
    )
    .unwrap();
    assert_eq!(db.get(id).unwrap().data.category, "设计灵感");
    let pending = db.begin_organize(id, None, true).unwrap();
    db.edit(
        id,
        Edits {
            tags: Some(vec!["我的标签".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(pending.cancelled());
    assert!(db.finish_organize(&pending, Ok(suggestion), true).is_err());
    let task = db.begin_check(id).unwrap().1;
    db.finish_check(&task, "restricted").unwrap();
    let b = db.get(id).unwrap();
    assert_eq!(b.data.tags, ["我的标签"]);
    assert_eq!(b.health.as_deref(), Some("restricted"));
    assert!(b.checked_at.is_some());
    let task = db.begin_check(id).unwrap().1;
    db.configure(Preferences {
        online: false,
        monitor: false,
    })
    .unwrap();
    assert!(task.cancelled());
    assert!(db.begin_check(id).is_err() && db.begin_organize(id, None, false).is_err());
}
