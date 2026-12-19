use std::{borrow::Cow, collections::HashMap};

use encoding_rs::{Encoding, UTF_8};
use scraper::{Html, Selector};
use serde_json::Value;
use url::Url;

use crate::{Metadata, article, clean, net, rules};

#[path = "video_page.rs"]
mod video_page;

fn encoding(text: &str) -> Option<&'static Encoding> {
    let (_, label) = text.split_once("charset")?;
    let label = label
        .trim_start()
        .strip_prefix('=')?
        .trim_start()
        .trim_start_matches(['\'', '"']);
    let label = label.split([';', '\'', '"', ' ', '>', '/']).next()?;
    Encoding::for_label(label.as_bytes())
}

fn decode<'a>(bytes: &'a [u8], content_type: &str) -> Cow<'a, str> {
    let encoding = encoding(content_type)
        .or_else(|| {
            let prefix = String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]);
            encoding(&prefix.to_ascii_lowercase())
        })
        .unwrap_or(UTF_8);
    encoding.decode(bytes).0
}

fn text(document: &Html, selector: &str, min_chars: usize) -> Option<String> {
    let selector = Selector::parse(selector).ok()?;
    document
        .select(&selector)
        .take(12)
        .map(article::snippet)
        .find(|value| value.chars().count() >= min_chars)
}

fn meta(document: &Html) -> HashMap<String, String> {
    let mut fields = HashMap::new();
    if let Ok(selector) = Selector::parse("meta[content]") {
        for element in document.select(&selector).take(256) {
            let key = element
                .attr("property")
                .or_else(|| element.attr("name"))
                .or_else(|| element.attr("itemprop"));
            if let (Some(key), Some(value)) = (key, element.attr("content")) {
                let value = clean(value, 8192);
                if !value.is_empty() {
                    fields
                        .entry(key.trim().to_ascii_lowercase())
                        .or_insert(value);
                }
            }
        }
    }
    fields
}

fn json_article(value: &Value) -> Option<&Value> {
    if let Some(array) = value.as_array() {
        return array.iter().find_map(json_article);
    }
    if let Some(graph) = value.get("@graph")
        && let Some(article) = json_article(graph)
    {
        return Some(article);
    }
    let kind = value.get("@type").and_then(Value::as_str).unwrap_or("");
    (value.get("headline").is_some()
        || matches!(
            kind,
            "Article" | "WebPage" | "BlogPosting" | "NewsArticle" | "Product" | "Recipe"
        ))
    .then_some(value)
}

fn structured_data(document: &Html, prefer_video: bool) -> Option<Value> {
    let selector = Selector::parse("script[type='application/ld+json']").ok()?;
    let mut fallback = None;
    for raw in document
        .select(&selector)
        .take(16)
        .filter_map(|node| node.text().next())
    {
        if raw.len() > 192 * 1024 {
            continue;
        }
        let Ok(data) = serde_json::from_str::<Value>(raw) else {
            continue;
        };
        let article = json_article(&data);
        if let Some(video) = video_page::schema(&data)
            && (prefer_video || article.is_none_or(|v| v["@type"] == "WebPage"))
        {
            return Some(video.clone());
        }
        if !prefer_video && article.is_some() {
            return article.cloned();
        }
        fallback = fallback.or_else(|| article.cloned());
    }
    fallback
}

fn json_image(base: &Url, value: &Value) -> Option<String> {
    match value {
        Value::String(src) => image_url(base, src),
        Value::Array(values) => values.iter().find_map(|v| json_image(base, v)),
        Value::Object(_) => ["url", "contentUrl", "url_list", "urlList"]
            .iter()
            .filter_map(|k| value.get(k))
            .find_map(|v| json_image(base, v)),
        _ => None,
    }
}

fn image_url(base: &Url, value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.starts_with('#') {
        return None;
    }
    let url = base.join(value).ok()?;
    if net::video_file(&url) {
        return None;
    }
    (url.scheme() == "https").then_some(())?;
    net::parse(url.as_str()).ok().map(Into::into)
}

fn meta_image(base: &Url, fields: &HashMap<String, String>) -> Option<String> {
    [
        "og:image:secure_url",
        "og:image",
        "og:image:url",
        "twitter:image",
        "twitter:image:src",
        "thumbnailurl",
        "image",
    ]
    .iter()
    .filter_map(|name| fields.get(*name))
    .find_map(|s| image_url(base, s))
}

fn challenge(title: &str) -> bool {
    let title = title.to_ascii_lowercase();
    [
        "just a moment",
        "attention required",
        "access denied",
        "captcha",
        "安全验证",
        "环境异常",
        "访问受限",
        "人机验证",
    ]
    .iter()
    .any(|term| title.contains(term))
}

/// Parse static HTML only. No web view, cookies, embedded scripts or subresource loading.
pub fn parse(page: net::Page, with_text: bool) -> Result<(Metadata, Option<String>), String> {
    let mut data = rules::baseline(&page.url);
    if page.content_type.starts_with("application/pdf") {
        rules::pdf(&mut data);
        return Ok((data, None));
    }
    if page.content_type.starts_with("image/") {
        data.image = image_url(&page.url, page.url.as_str());
        rules::add_tag(&mut data, "图片");
        return Ok((data, None));
    }
    let html = Html::parse_document(&decode(&page.bytes, &page.content_type));
    let fields = meta(&html);
    let field = |names: &[&str]| {
        names
            .iter()
            .find_map(|key| fields.get(*key).map(String::as_str))
    };
    let video = data.video.is_some()
        || field(&["og:type"]).is_some_and(|s| s == "video" || s.starts_with("video."));
    let json = structured_data(&html, video).unwrap_or(Value::Null);
    if rules::site_rule(&page.url).is_none()
        && let Some(site) = field(&["og:site_name", "application-name"])
            .or_else(|| json["publisher"]["name"].as_str())
            .map(|site| clean(site, 48))
            .filter(|site| !site.is_empty())
    {
        data.site = site;
    }
    let mut keywords = Vec::new();
    for value in [
        field(&["keywords", "news_keywords"]),
        field(&["article:tag", "video:tag"]),
        json["keywords"].as_str(),
    ]
    .into_iter()
    .flatten()
    .chain(
        json["keywords"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .take(10),
    ) {
        for term in value.split([',', '，', '、', ';', '；', '|']).take(12) {
            let term = clean(term, 21);
            if !term.is_empty() && term.chars().count() <= 20 {
                keywords.push(term);
            }
        }
    }
    if video || video_page::is_video(&json) {
        if data.video.is_none() {
            keywords.insert(0, "视频".into());
        }
        video_page::read(&mut data, &page.url, &html, &fields, &json)?;
        rules::classify(&mut data, &keywords);
        // Text adjacent to players is often unrelated discussion or recommendations.
        return Ok((data, None));
    }
    let title = field(&["og:title", "twitter:title"])
        .or_else(|| json["headline"].as_str())
        .or_else(|| json["name"].as_str())
        .map(|title| clean(title, 140))
        .filter(|title| !title.is_empty())
        .or_else(|| text(&html, "title", 1))
        .or_else(|| text(&html, "h1", 1))
        .ok_or("网页没有可用标题")?;
    if challenge(&title) {
        return Err("网站需要验证，无法读取预览".into());
    }
    data.title = clean(&title, 140);
    if let Some(description) = field(&["og:description", "description", "twitter:description"])
        .or_else(|| json["description"].as_str())
        .map(|description| clean(description, 260))
        .filter(|description| !description.is_empty())
        .or_else(|| {
            (data.description.is_empty())
                .then(|| {
                    text(
                        &html,
                        "article p, main p, #mw-content-text p, #js_content p",
                        20,
                    )
                })
                .flatten()
        })
    {
        data.description = description;
    }
    data.image = meta_image(&page.url, &fields).or_else(|| json_image(&page.url, &json["image"]));

    rules::classify(&mut data, &keywords);
    let body = if with_text {
        article::extract(&html, &data.title)
    } else {
        None
    };
    Ok((data, body))
}
