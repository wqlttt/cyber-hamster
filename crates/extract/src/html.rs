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

fn schema_type(value: &Value, wanted: &str) -> bool {
    let kind = &value["@type"];
    kind == wanted
        || kind
            .as_array()
            .is_some_and(|types| types.iter().any(|t| t == wanted))
}

// Resolve the page's explicit main entity across script blocks first. Otherwise
// a sidebar VideoObject must not displace a declared article, regardless of order.
fn structured_data(document: &Html, prefer_video: bool, article_markup: bool) -> Option<Value> {
    let selector = Selector::parse("script[type='application/ld+json']").ok()?;
    let data: Vec<Value> = document
        .select(&selector)
        .take(16)
        .filter_map(|node| node.text().next())
        .filter(|raw| raw.len() <= 192 * 1024)
        .filter_map(|raw| serde_json::from_str(raw).ok())
        .collect();
    let mut nodes = Vec::new();
    for value in &data {
        for root in value
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(std::slice::from_ref(value))
        {
            nodes.push(root);
            if let Some(graph) = root["@graph"].as_array() {
                nodes.extend(graph);
            }
        }
    }
    let article = |v: &Value| {
        ["Article", "BlogPosting", "NewsArticle", "Product", "Recipe"]
            .iter()
            .any(|k| schema_type(v, k))
            || (v.get("headline").is_some()
                && !video_page::is_video(v)
                && !schema_type(v, "WebPage"))
    };
    let by_id: HashMap<_, _> = nodes
        .iter()
        .copied()
        .filter(|n| article(n) || video_page::is_video(n))
        .filter_map(|n| Some((n["@id"].as_str()?, n)))
        .collect();
    // A WebPage can refer to its main entity by @id in a different script.
    let declared = nodes
        .iter()
        .copied()
        .filter(|node| schema_type(node, "WebPage"));
    for node in declared.chain(nodes.iter().copied()) {
        if let Some(main) = node.get("mainEntity") {
            let target = main["@id"]
                .as_str()
                .or_else(|| main.as_str())
                .and_then(|id| by_id.get(id).copied())
                .unwrap_or(main);
            if video_page::is_video(target) || article(target) {
                return Some(target.clone());
            }
        }
    }
    let mut videos = nodes.iter().copied().filter(|v| video_page::is_video(v));
    let video = videos.next().filter(|_| videos.next().is_none());
    let article = nodes.iter().copied().find(|v| article(v));
    let page = nodes.iter().copied().find(|v| schema_type(v, "WebPage"));
    (if prefer_video {
        video.or(article)
    } else if article_markup {
        article
    } else {
        article.or(video)
    })
    .or(page)
    .cloned()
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
    let title = title.trim().to_ascii_lowercase();
    let heading = title.split(" - ").next().unwrap_or_default();
    let heading = heading
        .split(" | ")
        .next()
        .unwrap_or_default()
        .trim_end_matches(['.', '…', '!', '！', ' ']);
    matches!(
        heading,
        "just a moment"
            | "attention required"
            | "access denied"
            | "captcha"
            | "安全验证"
            | "环境异常"
            | "访问受限"
            | "人机验证"
            | "请完成安全验证"
            | "请完成人机验证"
    ) || title.starts_with("attention required! | cloudflare")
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
    let tentative = crate::is_ambiguous_short_link(page.url.as_str());
    let video = (data.video.is_some() && !tentative)
        || field(&["og:type"]).is_some_and(|s| s == "video" || s.starts_with("video."));
    let article_markup = field(&["og:type"]) == Some("article")
        || (data.site == "哔哩哔哩" && page.url.path().starts_with("/read/"))
        || Selector::parse("article p, [itemprop=articleBody], #mw-content-text p, #js_content p")
            .ok()
            .is_some_and(|selector| html.select(&selector).next().is_some());
    let json = structured_data(&html, video, article_markup).unwrap_or(Value::Null);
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
    let article = article_markup
        || ["Article", "BlogPosting", "NewsArticle"]
            .iter()
            .any(|ty| schema_type(&json, ty));
    if video || (video_page::is_video(&json) && field(&["og:type"]) != Some("article")) {
        if data.video.is_none() {
            keywords.insert(0, "视频".into());
        }
        video_page::read(&mut data, &page.url, &html, &fields, &json)?;
        rules::classify(&mut data, &keywords);
        // Text adjacent to players is often unrelated discussion or recommendations.
        return Ok((data, None));
    }
    if article {
        data.video = None;
        data.confirmed_page = true;
    }
    let title = field(&["og:title", "twitter:title"])
        .or_else(|| json["headline"].as_str())
        .or_else(|| json["name"].as_str())
        .map(|title| clean(title, 140))
        .filter(|title| !title.is_empty())
        .or_else(|| text(&html, "title", 1))
        .or_else(|| text(&html, "h1", 1))
        .ok_or("网页没有可用标题")?;
    // An encyclopedia or technical article can itself be titled "CAPTCHA".
    let blocked = |title: &str| {
        challenge(title)
            && !(article
                && title.to_ascii_lowercase().starts_with("captcha")
                && text(
                    &html,
                    "article p, main p, [itemprop=articleBody], #mw-content-text p, #js_content p",
                    24,
                )
                .is_some())
    };
    if blocked(&title)
        || text(&html, "title", 1).is_some_and(|s| blocked(&s))
        || (!article
            && Selector::parse("#challenge-form, form#captcha-form")
                .ok()
                .is_some_and(|s| html.select(&s).next().is_some()))
    {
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
        article::extract(&html, &data.title).or_else(|| {
            // A script-rendered article may provide its public text in JSON-LD.
            // Metadata, previews and paywalled excerpts are not article bodies.
            if !article || json["isAccessibleForFree"] != true || article::wall(&data.title) {
                return None;
            }
            let body = clean(json["articleBody"].as_str()?, 12_000);
            if body.chars().filter(|c| c.is_alphanumeric()).count() < 24
                || article::wall(&body)
                || body == data.title
                || body.contains('<')
            {
                return None;
            }
            Some(
                format!("{}\n{body}", data.title)
                    .chars()
                    .take(12_000)
                    .collect(),
            )
        })
    } else {
        None
    };
    Ok((data, body))
}
