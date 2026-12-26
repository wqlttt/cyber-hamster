//! Keep the catalogue deliberately small and transparent. Match on host boundaries
//! so a name such as github.com.example.net cannot inherit GitHub's identity.
use percent_encoding::percent_decode_str;
use url::Url;

use crate::{Metadata, clean};

const LEARN: &str = "知识学习";
const CODE: &str = "开发技术";
const DESIGN: &str = "设计灵感";
const MEDIA: &str = "影音娱乐";
const READ: &str = "阅读写作";
const LIFE: &str = "生活方式";
const TOOL: &str = "实用工具";
const OTHER: &str = "未分类";

// Host suffix, display name, default category, source tag.
const SOURCES: &[(&str, &str, &str, &str)] = &[
    ("wikipedia.org", "维基百科", LEARN, "百科"),
    ("baike.baidu.com", "百度百科", LEARN, "百科"),
    ("zhihu.com", "知乎", LEARN, "问答"),
    ("coursera.org", "Coursera", LEARN, "课程"),
    ("arxiv.org", "arXiv", LEARN, "论文"),
    ("scholar.google.com", "Google 学术", LEARN, "论文"),
    ("github.com", "GitHub", CODE, "代码"),
    ("gitlab.com", "GitLab", CODE, "代码"),
    ("gitee.com", "Gitee", CODE, "代码"),
    ("stackoverflow.com", "Stack Overflow", CODE, "问答"),
    ("developer.mozilla.org", "MDN Web Docs", CODE, "文档"),
    ("developer.apple.com", "Apple Developer", CODE, "文档"),
    ("developer.android.com", "Android Developers", CODE, "文档"),
    ("docs.python.org", "Python 文档", CODE, "Python"),
    ("npmjs.com", "npm", CODE, "JavaScript"),
    ("tauri.app", "Tauri", CODE, "Rust"),
    ("docs.rs", "Docs.rs", CODE, "Rust"),
    ("rust-lang.org", "Rust", CODE, "Rust"),
    ("crates.io", "crates.io", CODE, "Rust"),
    ("juejin.cn", "稀土掘金", CODE, "技术文章"),
    ("csdn.net", "CSDN", CODE, "技术文章"),
    ("figma.com", "Figma", DESIGN, "设计"),
    ("canva.com", "Canva", DESIGN, "设计"),
    ("dribbble.com", "Dribbble", DESIGN, "灵感"),
    ("behance.net", "Behance", DESIGN, "作品集"),
    ("pinterest.com", "Pinterest", DESIGN, "灵感"),
    ("unsplash.com", "Unsplash", DESIGN, "摄影"),
    ("huaban.com", "花瓣网", DESIGN, "灵感"),
    ("youtube.com", "YouTube", MEDIA, "视频"),
    ("youtu.be", "YouTube", MEDIA, "视频"),
    ("bilibili.com", "哔哩哔哩", MEDIA, "视频"),
    ("b23.tv", "哔哩哔哩", MEDIA, "视频"),
    ("douyin.com", "抖音", MEDIA, "短视频"),
    ("iesdouyin.com", "抖音", MEDIA, "短视频"),
    ("tiktok.com", "TikTok", MEDIA, "短视频"),
    ("music.163.com", "网易云音乐", MEDIA, "音乐"),
    ("podcasts.apple.com", "Apple 播客", MEDIA, "播客"),
    ("spotify.com", "Spotify", MEDIA, "音频"),
    ("xiaoyuzhoufm.com", "小宇宙", MEDIA, "播客"),
    ("movie.douban.com", "豆瓣电影", MEDIA, "电影"),
    ("book.douban.com", "豆瓣读书", READ, "图书"),
    ("mp.weixin.qq.com", "微信公众号", READ, "公众号"),
    ("weread.qq.com", "微信读书", READ, "图书"),
    ("sspai.com", "少数派", READ, "文章"),
    ("medium.com", "Medium", READ, "文章"),
    ("substack.com", "Substack", READ, "文章"),
    ("jianshu.com", "简书", READ, "文章"),
    ("xiaohongshu.com", "小红书", LIFE, "笔记"),
    ("xhslink.com", "小红书", LIFE, "笔记"),
    ("weibo.com", "微博", LIFE, "社交"),
    ("x.com", "X", LIFE, "社交"),
    ("twitter.com", "X", LIFE, "社交"),
    ("instagram.com", "Instagram", LIFE, "社交"),
    ("taobao.com", "淘宝", LIFE, "购物"),
    ("jd.com", "京东", LIFE, "购物"),
    ("tmall.com", "天猫", LIFE, "购物"),
    ("notion.so", "Notion", TOOL, "笔记"),
    ("notion.site", "Notion", TOOL, "笔记"),
    ("notion.com", "Notion", TOOL, "笔记"),
    ("feishu.cn", "飞书", TOOL, "协作"),
    ("docs.google.com", "Google 文档", TOOL, "文档"),
    ("maps.google.com", "Google 地图", TOOL, "地图"),
    ("drive.google.com", "Google 云端硬盘", TOOL, "网盘"),
    ("pan.baidu.com", "百度网盘", TOOL, "网盘"),
    ("apple.com", "Apple", OTHER, ""),
];

// Match meaningful words in the title and publisher keywords before the description.
// ASCII tokens use boundaries, so “trust” won't be labelled as “Rust”.
const TOPICS: &[(&str, &str, &[&str])] = &[
    (CODE, "Rust", &["rust", "rustlang"]),
    (CODE, "Python", &["python"]),
    (CODE, "JavaScript", &["javascript"]),
    (CODE, "TypeScript", &["typescript"]),
    (CODE, "前端", &["前端", "css", "react", "vue"]),
    (CODE, "编程", &["编程", "软件开发", "programming"]),
    (
        CODE,
        "数据库",
        &["数据库", "sqlite", "postgresql", "sql", "database"],
    ),
    (CODE, "API", &["api", "接口文档"]),
    (CODE, "开源", &["开源", "open source", "open-source"]),
    (
        CODE,
        "AI",
        &["人工智能", "机器学习", "大模型", "machine learning", "ai"],
    ),
    (
        DESIGN,
        "交互设计",
        &["交互设计", "用户体验", "ux", "ui", "界面设计"],
    ),
    (DESIGN, "排版", &["排版", "字体设计", "typography"]),
    (DESIGN, "设计", &["设计", "design"]),
    (DESIGN, "摄影", &["摄影", "photography"]),
    (LEARN, "教程", &["教程", "入门指南", "tutorial"]),
    (LEARN, "课程", &["公开课", "课程", "course"]),
    (LEARN, "论文", &["论文", "学术研究", "research paper"]),
    (
        LEARN,
        "科学",
        &["科学", "数学", "物理学", "生物学", "science"],
    ),
    (MEDIA, "播客", &["播客", "podcast"]),
    (MEDIA, "电影", &["电影", "影评", "movie"]),
    (MEDIA, "音乐", &["音乐", "music"]),
    (MEDIA, "视频", &["视频", "video"]),
    (READ, "阅读", &["读书", "书评", "阅读", "book review"]),
    (READ, "写作", &["写作", "随笔", "散文", "writing"]),
    (LIFE, "旅行", &["旅行", "旅游", "游记", "自由行", "travel"]),
    (LIFE, "美食", &["美食", "菜谱", "食谱", "烘焙", "recipe"]),
    (LIFE, "运动", &["健身", "跑步", "骑行", "fitness"]),
    (TOOL, "效率", &["效率工具", "生产力工具", "productivity"]),
    (
        TOOL,
        "在线工具",
        &["在线工具", "转换器", "生成器", "converter"],
    ),
];

fn matches(haystack: &str, needle: &str) -> bool {
    if !needle.is_ascii() {
        return haystack.contains(needle);
    }
    haystack.match_indices(needle).any(|(start, _)| {
        let end = start + needle.len();
        !haystack
            .as_bytes()
            .get(start.wrapping_sub(1))
            .is_some_and(u8::is_ascii_alphanumeric)
            && !haystack
                .as_bytes()
                .get(end)
                .is_some_and(u8::is_ascii_alphanumeric)
    })
}

pub fn add_tag(metadata: &mut Metadata, tag: &str) {
    let tag = tag.trim().trim_start_matches('#').trim();
    if !tag.is_empty()
        && metadata.tags.len() < 5
        && tag.chars().count() <= 20
        && !tag.contains("://")
        && !metadata
            .tags
            .iter()
            .any(|prev| prev.eq_ignore_ascii_case(tag) || (tag == "视频" && prev == "短视频"))
    {
        metadata.tags.push(tag.into());
    }
}

pub fn classify(metadata: &mut Metadata, keywords: &[String]) {
    for text in [
        metadata.title.to_lowercase(),
        keywords.join(" ").to_lowercase(),
        metadata.description.to_lowercase(),
    ] {
        if text.is_empty() {
            continue;
        }
        for &(category, tag, words) in TOPICS {
            if words.iter().any(|word| matches(&text, word)) {
                if metadata.category == OTHER {
                    metadata.category = category.into();
                }
                add_tag(metadata, tag);
            }
        }
    }
    for keyword in keywords {
        add_tag(metadata, keyword);
    }
}

pub fn site_rule(url: &Url) -> Option<(&'static str, &'static str, &'static str)> {
    let host = url.host_str()?.trim_end_matches('.');
    SOURCES.iter().find_map(|&(suffix, site, category, tag)| {
        let prefix = host.strip_suffix(suffix)?;
        (prefix.is_empty() || prefix.ends_with('.')).then_some((site, category, tag))
    })
}

pub fn baseline(url: &Url) -> Metadata {
    let host = url.host_str().unwrap_or_default().trim_end_matches('.');
    let (site, category, tag) =
        site_rule(url).unwrap_or((host.strip_prefix("www.").unwrap_or(host), OTHER, ""));
    let path = percent_decode_str(url.path()).decode_utf8_lossy();
    let parts: Vec<_> = path.split('/').filter(|part| !part.is_empty()).collect();
    let direct = crate::net::video_file(url);
    let video = direct
        || match (site, parts.as_slice()) {
            ("抖音", ["video", _, ..] | ["share", "video", _, ..])
            | ("YouTube", ["shorts" | "embed", _, ..])
            | ("哔哩哔哩", ["video", _, ..])
            | ("TikTok", [_, "video", _, ..]) => true,
            ("YouTube", ["watch"]) => url.query_pairs().any(|(k, v)| k == "v" && !v.is_empty()),
            ("抖音", _)
                if url
                    .query_pairs()
                    .any(|(k, v)| k == "modal_id" && !v.is_empty()) =>
            {
                true
            }
            (_, [_]) => matches!(
                host,
                "v.douyin.com" | "youtu.be" | "vm.tiktok.com" | "vt.tiktok.com" | "b23.tv"
            ),
            _ => false,
        };
    let mut metadata = Metadata {
        url: url.to_string(),
        title: site.into(),
        site: site.into(),
        description: String::new(),
        category: category.into(),
        tags: Vec::new(),
        image: None,
        confirmed_page: false,
        video: video.then(Default::default),
    };
    add_tag(&mut metadata, tag);
    if direct {
        metadata.category = MEDIA.into();
        add_tag(&mut metadata, "视频");
    }
    match (site, parts.as_slice()) {
        (_, [.., file]) if direct => metadata.title = clean(file, 140),
        _ if video => metadata.title = format!("{site}视频"),
        ("维基百科", _) => {
            let language = host.split('.').next().unwrap_or_default();
            add_tag(
                &mut metadata,
                match language {
                    "zh" => "中文",
                    "en" => "英文",
                    "ja" => "日文",
                    "fr" => "法文",
                    "de" => "德文",
                    _ => "",
                },
            );
            let article = match parts.as_slice() {
                ["w", "index.php"] => url
                    .query_pairs()
                    .find(|(key, _)| key == "title")
                    .map(|(_, value)| value.into_owned()),
                [route, _, ..]
                    if *route == "wiki" || *route == "zh" || route.starts_with("zh-") =>
                {
                    Some(parts[1..].join("/"))
                }
                [] => Some(String::new()),
                _ => None,
            };
            metadata.title = match article.as_deref() {
                Some("" | "Wikipedia:首页" | "Wikipedia:首頁") if language == "zh" => {
                    metadata.description =
                        "中文维基百科首页，可以在这里检索和浏览百科条目。".into();
                    "维基百科，自由的百科全书".into()
                }
                Some("" | "Main_Page") => "Wikipedia".into(),
                Some(title) => clean(&title.replace('_', " "), 140),
                None => site.into(),
            };
        }
        ("GitHub" | "GitLab" | "Gitee", [owner, repo, ..]) => {
            metadata.title = clean(&format!("{owner}/{repo}"), 140);
        }
        (_, [.., last]) if last.contains(char::is_alphabetic) && last.chars().count() < 90 => {
            let name = last.strip_suffix(".html").unwrap_or(last);
            // Opaque share IDs are less helpful than the site name.
            if let Some(human) = readable(name, category == OTHER) {
                metadata.title = human;
            }
        }
        _ => {}
    }
    if metadata.title.is_empty() {
        metadata.title = metadata.site.clone();
    }
    if path.to_ascii_lowercase().ends_with(".pdf") {
        pdf(&mut metadata);
    }
    metadata
}

fn readable(name: &str, allow_single_word: bool) -> Option<String> {
    let name = clean(name, 100);
    let human = !name.is_ascii()
        || name.contains(['-', '_', ' ', '.'])
        || (allow_single_word
            && name.len() <= 15
            && name.chars().all(|ch| ch.is_ascii_lowercase()));
    (human && name.chars().count() >= 2).then(|| name.replace(['_', '-'], " "))
}

pub fn pdf(metadata: &mut Metadata) {
    if metadata.category == OTHER {
        metadata.category = READ.into();
    }
    add_tag(metadata, "PDF");
}
