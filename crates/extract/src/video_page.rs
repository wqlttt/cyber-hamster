//! Read the metadata of one public post. Never traverse a playlist, fetch a media URL,
//! execute page JavaScript or turn a player page's surrounding text into a transcript.
use std::collections::HashMap;

use percent_encoding::percent_decode_str;
use scraper::{Html, Selector};
use serde_json::Value;
use url::Url;

use super::{challenge, image_url, json_image, meta_image, text};
use crate::{Metadata, VideoInfo, clean, rules, share};

pub(super) fn is_video(v: &Value) -> bool {
    let kind = &v["@type"];
    kind == "VideoObject"
        || kind
            .as_array()
            .is_some_and(|types| types.iter().any(|t| t == "VideoObject"))
}

// Only use a top-level VideoObject, a declared main entity, or an unambiguous
// entry in a graph. In particular, don't descend into ItemList recommendations.
pub(super) fn schema(data: &Value) -> Option<&Value> {
    if is_video(data) {
        return Some(data);
    }
    let main = &data["mainEntity"];
    if is_video(main) {
        return Some(main);
    }
    let nodes = data.as_array().or_else(|| data["@graph"].as_array())?;
    for main in nodes.iter().filter_map(|v| v.get("mainEntity")) {
        if is_video(main) {
            return Some(main);
        }
        if let Some(id) = main["@id"].as_str().or_else(|| main.as_str()) {
            return nodes.iter().find(|v| is_video(v) && v["@id"] == id);
        }
    }
    let mut videos = nodes.iter().filter(|v| is_video(v));
    let first = videos.next()?;
    videos.next().is_none().then_some(first)
}

fn author(value: &Value) -> Option<&str> {
    match value {
        Value::String(s) => Some(s),
        Value::Array(items) => items.iter().find_map(author),
        _ => value["name"]
            .as_str()
            .or_else(|| value["nickname"].as_str()),
    }
}

// A share page may embed several posts. The exact post ID has to agree with
// the final destination before using its description, byline or still image.
fn matching_post<'a>(value: &'a Value, id: &str) -> Option<&'a Value> {
    if let Some(post_id) = value.get("aweme_id").or_else(|| value.get("awemeId")) {
        let matches = post_id.as_str() == Some(id)
            || post_id
                .as_u64()
                .is_some_and(|number| number.to_string() == id);
        return matches.then_some(value);
    }
    match value {
        Value::Array(items) => items.iter().find_map(|item| matching_post(item, id)),
        Value::Object(fields) => fields.values().find_map(|field| matching_post(field, id)),
        _ => None,
    }
}

#[derive(Default)]
struct Post {
    caption: Option<String>,
    author: Option<String>,
    cover: Option<String>,
}

fn douyin_post(html: &Html, url: &Url) -> Option<Post> {
    let id = url
        .path()
        .split("/video/")
        .nth(1)
        .and_then(|s| s.split('/').next())
        .map(str::to_owned)
        .or_else(|| {
            url.query_pairs()
                .find(|(k, _)| k == "modal_id")
                .map(|(_, v)| v.into_owned())
        })?;
    if id.is_empty() || !id.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let selector = Selector::parse("script:not([src])").ok()?;
    html.select(&selector).take(64).find_map(|script| {
        let raw = script.text().next()?.trim();
        let state: Value = if script.attr("id") == Some("RENDER_DATA") {
            serde_json::from_slice(&percent_decode_str(raw).collect::<Vec<_>>()).ok()?
        } else {
            let json = raw
                .strip_prefix("window._ROUTER_DATA")?
                .trim_start()
                .strip_prefix('=')?;
            serde_json::from_str(json.trim().trim_end_matches(';')).ok()?
        };
        let item = matching_post(&state, &id)?;
        let video = &item["video"];
        Some(Post {
            caption: item["desc"].as_str().map(str::to_owned),
            author: author(&item["author"]).map(str::to_owned),
            cover: ["origin_cover", "originCover", "cover"]
                .iter()
                .find_map(|key| json_image(url, &video[key])),
        })
    })
}

fn wall(s: &str) -> bool {
    challenge(s)
        || matches!(
            s.trim(),
            "登录" | "Sign in" | "Log in" | "验证码" | "验证中"
        )
        || [
            "安全校验",
            "请完成验证",
            "请先完成验证",
            "请验证您是人类",
            "登录抖音",
            "登录后",
            "请登录后",
            "请先登录",
            "扫码登录",
            "该作品已",
            "该视频已",
            "暂时无法播放",
            "作品暂时无法查看",
            "视频已删除",
            "视频不存在",
            "作品不存在",
            "视频已下架",
        ]
        .iter()
        .any(|term| s.starts_with(term))
}

fn meaningful(raw: &str, site: &str) -> Option<String> {
    let value = clean(raw, 512);
    let mut s = value.trim();
    for separator in [" - ", " | ", " _ "] {
        if let Some((title, suffix)) = s.rsplit_once(separator)
            && (suffix == site || (site == "抖音" && suffix.contains("发布在抖音")))
        {
            s = title.trim();
        }
    }
    if s.is_empty()
        || s.eq_ignore_ascii_case(site)
        || wall(s)
        || matches!(
            s,
            "抖音短视频" | "抖音视频" | "记录美好生活" | "相关推荐" | "猜你喜欢"
        )
        || [
            "http://",
            "https://",
            "抖音是一个",
            "抖音短视频，",
            "来抖音，记录美好生活",
            "抖音 - 记录美好生活",
            "抖音-记录美好生活",
            "抖音，记录美好生活",
            "Enjoy the videos and music you love",
        ]
        .iter()
        .any(|prefix| s.starts_with(prefix))
    {
        return None;
    }
    Some(s.to_owned())
}

pub(super) fn read(
    data: &mut Metadata,
    url: &Url,
    html: &Html,
    fields: &HashMap<String, String>,
    json: &Value,
) -> Result<(), String> {
    let get = |key: &str| fields.get(key).map(String::as_str);
    let title = text(html, "title", 1);
    if title.as_deref().is_some_and(wall) || get("og:title").is_some_and(wall) {
        return Err("网站需要验证，无法读取预览".into());
    }
    let post = if rules::site_rule(url).is_some_and(|(site, _, _)| site == "抖音") {
        douyin_post(html, url).unwrap_or_default()
    } else {
        Post::default()
    };
    let first = |candidates: &[Option<&str>]| {
        candidates
            .iter()
            .flatten()
            .find_map(|s| meaningful(s, &data.site))
    };
    let description = first(&[
        post.caption.as_deref(),
        json["description"].as_str(),
        get("og:description"),
        get("twitter:description"),
        get("description"),
    ]);
    let heading = first(&[
        post.caption.as_deref(),
        json["name"].as_str(),
        json["headline"].as_str(),
        get("og:title"),
        get("twitter:title"),
        title.as_deref(),
    ])
    .or_else(|| text(html, "h1", 2).and_then(|s| meaningful(&s, &data.site)));
    let author = first(&[
        post.author.as_deref(),
        author(&json["author"]),
        author(&json["creator"]),
        get("author"),
        get("og:author"),
        get("article:author"),
        get("twitter:creator"),
    ])
    .map(|name| clean(&name, 60));
    let mut strip_topics = |raw: String| {
        let body = share::topics(&raw, data);
        (!body.is_empty()).then(|| body.to_owned())
    };
    let heading = heading.and_then(&mut strip_topics);
    let caption = description
        .and_then(strip_topics)
        .or_else(|| heading.clone());
    let label = heading.as_ref().or(caption.as_ref());
    let poster = || {
        let selector = Selector::parse("video[poster]").ok()?;
        let mut videos = html.select(&selector);
        let poster = videos.next()?.attr("poster")?;
        if videos.next().is_some() {
            return None;
        }
        image_url(url, poster)
    };
    // A logo on a validation page is not a video cover. With no useful text
    // accept only images explicitly marked as thumbnails for a single player.
    let explicit = post
        .cover
        .or_else(|| json_image(url, &json["thumbnailUrl"]));
    if let Some(label) = label {
        data.title = clean(label, 140);
        if let Some(value) = &caption
            && value != &data.title
        {
            data.description = clean(value, 260);
        }
        data.image = explicit
            .or_else(|| meta_image(url, fields))
            .or_else(|| json_image(url, &json["image"]))
            .or_else(poster);
    } else {
        data.image = Some(
            explicit
                .or_else(poster)
                .ok_or("网页没有提供这条视频的有效信息")?,
        );
    }
    data.video = Some(VideoInfo {
        caption,
        author,
        from_share: false,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{Metadata, html, net};

    const PAGE: &str = "https://www.iesdouyin.com/share/video/7320001234567890123/";

    fn parse(url: &str, source: &str) -> Result<Metadata, String> {
        let (item, text) = html::parse(
            net::Page {
                url: net::parse(url)?,
                content_type: "text/html".into(),
                bytes: source.as_bytes().to_owned(),
            },
            true,
        )?;
        assert!(
            text.is_none(),
            "never use unrelated discussion as a transcript"
        );
        Ok(item)
    }

    #[test]
    fn share_page_only_uses_the_requested_post_and_still_image() {
        let item = parse(PAGE, r#"
          <title>抖音 - 记录美好生活</title>
          <meta property="og:image" content="https://example.com/logo.png">
          <script>window._ROUTER_DATA = {"loaderData":{"video_(id)/page":{"videoInfoRes":{"item_list":[
            {"aweme_id":"123", "desc":"推荐视频", "video":{"cover":{"url_list":["https://cdn.example/wrong.jpeg"]}}},
            {"aweme_id":"7320001234567890123", "desc":"手把手做番茄汤 #家常菜 #美食",
             "author":{"nickname":"小厨师"}, "video":{
             "play_addr":{"url_list":["https://cdn.example/movie.mp4"]},
             "cover":{"url_list":["https://localhost/bad","https://cdn.example/still.jpeg?sig=x"]}}
            }]}}}};</script>
          <main>评论和其他推荐的短视频，不能把这段内容当成视频的故事或配音，不应出现在简介里。</main>
        "#).unwrap();
        assert_eq!(item.title, "手把手做番茄汤");
        assert_eq!(item.tags, ["短视频", "家常菜", "美食"]);
        assert_eq!(
            item.image.as_deref(),
            Some("https://cdn.example/still.jpeg?sig=x")
        );
        assert!(!serde_json::to_string(&item).unwrap().contains("movie.mp4"));
        let info = item.video.unwrap();
        assert_eq!(info.caption.as_deref(), Some("手把手做番茄汤"));
        assert_eq!(info.author.as_deref(), Some("小厨师"));
        assert!(!info.from_share);
    }

    #[test]
    fn percent_encoded_post_requires_matching_id_even_without_title() {
        let payload = r#"{"aweme":{"awemeId":7320001234567890123,"desc":"夜景拍摄技巧","video":{"originCover":{"urlList":["https://cdn.example/night.jpg"]}}}}"#;
        let encoded =
            percent_encoding::utf8_percent_encode(payload, percent_encoding::NON_ALPHANUMERIC);
        let source =
            format!(r#"<script id="RENDER_DATA" type="application/json">{encoded}</script>"#);
        let data = parse(PAGE, &source).unwrap();
        assert_eq!(data.title, "夜景拍摄技巧");
        assert_eq!(data.image.as_deref(), Some("https://cdn.example/night.jpg"));
        assert!(parse("https://www.douyin.com/video/123", &source).is_err());
    }

    #[test]
    fn schema_prefers_main_video_over_graph_neighbors_and_rejects_bad_images() {
        let item = parse(
            "https://example.com/watch/123",
            r##"
         <script type="application/ld+json">
           {"@graph":[
             {"@type":"WebPage","mainEntity":{"@id":"#main"}},
             {"@type":"VideoObject","name":"推荐视频","@id":"#other"},
             {"@type":["CreativeWork","VideoObject"],"@id":"#main","name":"陶艺教程",
               "description":"拉坯成型的三个步骤","author":[{"name":"喜陶"}],
               "thumbnailUrl":["http://cdn.example/cover.png","https://cdn.example/clip.MP4?x=3",
                               {"url":"//cdn.example/thumb.webp"}],
               "contentUrl":"https://example.com/hidden.mp4"}
             ]}
         </script>
        "##,
        )
        .unwrap();
        assert_eq!(item.title, "陶艺教程");
        let info = item.video.unwrap();
        assert_eq!(info.caption.as_deref(), Some("拉坯成型的三个步骤"));
        assert_eq!(info.author.as_deref(), Some("喜陶"));
        assert_eq!(
            item.image.as_deref(),
            Some("https://cdn.example/thumb.webp")
        );
    }

    #[test]
    fn open_graph_and_poster_are_fallbacks_not_streams() {
        let item = parse(PAGE, r#"
          <meta property="og:title" content="街拍构图 - 抖音">
          <meta property="og:description" content="掌握三分法 - 张三于2024年发布在抖音，已经收获了很多喜欢">
          <meta name="author" content="张三">
          <meta property="og:image" content="//cdn.example/file.m3u8">
          <meta property="og:video" content="https://cdn.example/clip.mp4">
          <video poster="/a.jpeg" src="movie.mp4"></video>
        "#).unwrap();
        assert_eq!(item.title, "街拍构图");
        assert_eq!(
            item.image.as_deref(),
            Some("https://www.iesdouyin.com/a.jpeg")
        );
        let info = item.video.unwrap();
        assert_eq!(info.author.as_deref(), Some("张三"));
        assert_eq!(info.caption.as_deref(), Some("掌握三分法"));
        let item = parse(PAGE, "<video poster='/still.jpg'></video>").unwrap();
        assert!(item.image.is_some() && item.video.unwrap().caption.is_none());
    }

    #[test]
    fn challenge_scripts_generic_prompts_and_recommendations_are_not_captions() {
        for page in [
            r#"<meta charset="utf-8"><script>window.checkPage("验证中");</script>"#,
            "<title>请先登录 - 抖音</title>",
            "<title>验证码</title>",
            "<title>安全验证</title><meta property='og:title' content='推荐标题'>",
            "<title>抖音 - 记录美好生活</title><meta property='og:image' content='/logo.jpg'>",
            r#"<script type="application/ld+json">{"@type":"ItemList","itemListElement":[{"@type":"VideoObject","name":"推荐"}]}</script>"#,
        ] {
            assert!(parse(PAGE, page).is_err(), "{page}");
        }
        let src = r#"<script type="application/ld+json">{"@type":"VideoObject",
          "name":"制作豆腐","contentUrl":"https://cdn.example/stream"}</script>"#;
        assert_eq!(parse(PAGE, src).unwrap().image, None);
    }
}
