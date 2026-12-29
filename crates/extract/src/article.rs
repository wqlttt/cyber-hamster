//! Extract public page prose from the DOM already used to read bookmark metadata.
use scraper::{ElementRef, Html, Selector};
use serde_json::Value;
use std::collections::HashSet;

use crate::clean;

const LIMIT: usize = 12_000;
const MAX_DEPTH: usize = 128;

// Larger is more specific. Each candidate is a slice into a single text buffer.
fn priority(el: ElementRef<'_>) -> u8 {
    let element = el.value();
    if matches!(
        element.id(),
        Some(
            "mw-content-text"
                | "js_content"
                | "article_content"
                | "article-body"
                | "article-content"
                | "post-content"
                | "readme"
        )
    ) || el.attr("itemprop") == Some("articleBody")
        || el.attr("class").is_some_and(|classes| {
            classes.split_ascii_whitespace().any(|s| {
                matches!(
                    s,
                    "article-content"
                        | "article__content"
                        | "article-body"
                        | "article__body"
                        | "entry-content"
                        | "post-body"
                        | "post-content"
                        | "markdown-section"
                        | "theme-doc-markdown"
                        | "wp-block-post-content"
                        | "rich_media_content"
                        | "Post-RichTextContainer"
                        | "markdown-body"
                        | "mw-parser-output"
                )
            })
        })
    {
        4
    } else if element.name() == "article" || el.attr("role") == Some("article") {
        3
    } else if element.name() == "main" || el.attr("role") == Some("main") {
        2
    } else if element.name() == "body" {
        1
    } else {
        0
    }
}

fn skip(el: ElementRef<'_>) -> bool {
    excluded(el, false)
}

fn hidden(el: ElementRef<'_>, completed: bool) -> bool {
    if (!completed && el.attr("hidden").is_some())
        || el.attr("inert").is_some()
        || el
            .attr("aria-hidden")
            .is_some_and(|s| s.eq_ignore_ascii_case("true"))
        || el
            .attr("contenteditable")
            .is_some_and(|s| !s.eq_ignore_ascii_case("false"))
    {
        return true;
    }
    if let Some(style) = el.attr("style") {
        let mut css = style.to_ascii_lowercase();
        css.retain(|c| !c.is_ascii_whitespace());
        if css.contains("display:none")
            || css.contains("visibility:hidden")
            || css
                .split(';')
                .any(|pair| matches!(pair, "opacity:0" | "opacity:0!important"))
        {
            return true;
        }
    }
    el.attr("class").is_some_and(|s| {
        s.split_ascii_whitespace()
            .any(|c| matches!(c, "hidden" | "sr-only" | "visually-hidden" | "d-none"))
    })
}

fn excluded(el: ElementRef<'_>, completed: bool) -> bool {
    if matches!(
        el.value().name(),
        "head"
            | "script"
            | "style"
            | "template"
            | "noscript"
            | "svg"
            | "iframe"
            | "canvas"
            | "form"
            | "button"
            | "input"
            | "textarea"
            | "select"
            | "dialog"
            | "menu"
            | "nav"
            | "aside"
            | "header"
            | "footer"
            | "sup"
    ) || matches!(
        el.attr("role"),
        Some(
            "menu"
                | "navigation"
                | "dialog"
                | "banner"
                | "contentinfo"
                | "complementary"
                | "textbox"
                | "search"
        )
    ) || (el.value().name() == "details" && el.attr("open").is_none())
        || hidden(el, completed)
    {
        return true;
    }
    ["id", "class"]
        .into_iter()
        .filter_map(|key| el.attr(key))
        .any(|value| {
            value
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|word| {
                    matches!(
                        word,
                        "comment"
                            | "comments"
                            | "commentlist"
                            | "replies"
                            | "related"
                            | "recommendations"
                            | "nav"
                            | "navbar"
                            | "sidebar"
                            | "menu"
                            | "breadcrumb"
                            | "breadcrumbs"
                            | "toc"
                            | "footer"
                            | "share"
                            | "social"
                            | "banner"
                            | "ad"
                            | "ads"
                            | "advertisement"
                            | "sponsored"
                            | "newsletter"
                            | "promo"
                            | "pagination"
                            | "recommend"
                            | "references"
                            | "editsection"
                            | "cookies"
                            | "cookie"
                            | "consent"
                            | "paywall"
                            | "login"
                            | "captcha"
                            | "challenge"
                    )
                })
        })
}

// Structured data normally lives in <head>. Do not lift a script (or the
// fallback description) out of a hidden wrapper, sidebar or comment section.
pub(super) fn eligible_source(el: ElementRef<'_>) -> bool {
    !hidden(el, false)
        && !el
            .ancestors()
            .filter_map(ElementRef::wrap)
            .enumerate()
            .any(|(depth, parent)| {
                depth >= MAX_DEPTH || (parent.value().name() != "head" && skip(parent))
            })
}

/// Fallback headings and lead paragraphs can contain embedded scripts and
/// hidden text. Apply the same exclusions before using one as a title.
pub fn snippet(element: ElementRef<'_>) -> String {
    if skip(element) || !eligible_source(element) {
        return String::new();
    }
    let mut raw = String::new();
    let mut left = 1200;
    let mut stack = vec![element.children()];
    while let Some(children) = stack.last_mut() {
        let Some(node) = children.next() else {
            stack.pop();
            continue;
        };
        if let Some(text) = node.value().as_text() {
            for ch in text.chars().take(left) {
                raw.push(ch);
                left -= 1;
            }
            if left == 0 {
                break;
            }
        } else if let Some(el) = ElementRef::wrap(node)
            && stack.len() < MAX_DEPTH
            && !skip(el)
        {
            stack.push(el.children());
        }
    }
    clean(&raw, 260)
}

fn gated(text: &str) -> bool {
    [
        "verify you are human",
        "checking your browser",
        "sign in to continue",
        "log in to continue",
        "subscribe to continue",
        "subscribe to read",
        "sign in to read",
        "log in to read",
        "请完成验证",
        "完成安全验证",
        "点击验证",
        "登录后查看",
        "登录后阅读",
        "登录后继续",
        "订阅后阅读",
        "付费后阅读",
        "扫码登录",
        "环境异常",
        "滑动验证码",
    ]
    .iter()
    .any(|token| text.contains(token))
}

fn boilerplate(text: &str) -> bool {
    [
        "enable javascript and cookies",
        "enable javascript to run this app",
        "enable javascript to continue",
        "accept all cookies",
        "we use cookies",
        "同意隐私政策",
    ]
    .iter()
    .any(|token| text.contains(token))
}

pub(super) fn wall(line: &str) -> bool {
    let text = line.to_ascii_lowercase();
    gated(&text) || boilerplate(&text)
}

// A gate in the displayed page rules out every fallback, including JSON.
struct AccessGate;

#[derive(Default)]
struct Prose {
    text: String,
    score: usize,
    line: String,
    plain: usize,
}

impl Prose {
    // Discard isolated link lists and navigation labels but retain links in sentences.
    fn flush(&mut self, title: &str) -> Result<(), AccessGate> {
        if self.plain >= 4 {
            let line = clean(&self.line, LIMIT);
            let lower = line.to_ascii_lowercase();
            if gated(&lower) {
                return Err(AccessGate);
            }
            if self.plain >= 6
                && !line.is_empty()
                && !line.eq_ignore_ascii_case(title)
                && !boilerplate(&lower)
            {
                self.text.push_str(&line);
                self.text.push('\n');
                self.score += self.plain;
            }
        }
        self.line.clear();
        self.plain = 0;
        Ok(())
    }
}

// A React streamed response can put the visible article in a hidden S: segment
// until a matching $RC call replaces the B: placeholder. Only recognize that
// exact hand-off. Never evaluate JavaScript or lift other visibility filters.
fn completed_segments(html: &Html) -> HashSet<String> {
    let mut slots = HashSet::new();
    let mut completed = HashSet::new();
    let selected = Selector::parse("template[id], script:not([src])").unwrap();
    for el in html.select(&selected) {
        if let Some(id) = el.attr("id").filter(|_| el.value().name() == "template") {
            if id.starts_with("B:")
                && id.len() > 2
                && id.len() <= 48
                && id[2..].bytes().all(|c| c.is_ascii_hexdigit())
                && el.prev_sibling().is_some_and(|node| {
                    node.value()
                        .as_comment()
                        .is_some_and(|comment| &**comment == "$?")
                })
                && eligible_source(el)
            {
                slots.insert(id);
            }
            continue;
        }
        if slots.is_empty()
            || el.attr("type").is_some_and(|t| {
                !matches!(t, "text/javascript" | "application/javascript" | "module")
            })
            || !eligible_source(el)
        {
            continue;
        }
        for src in el.text() {
            for call in src.split(';').map(str::trim) {
                let Some(args) = call.strip_prefix("$RC(").and_then(|s| s.strip_suffix(')')) else {
                    continue;
                };
                if args.len() > 112 {
                    continue;
                }
                let Ok([slot, id]) = serde_json::from_str::<[String; 2]>(&format!("[{args}]"))
                else {
                    continue;
                };
                if slots.remove(slot.as_str())
                    && id.starts_with("S:")
                    && id.len() > 2
                    && id[2..].bytes().all(|c| c.is_ascii_hexdigit())
                {
                    completed.insert(id);
                }
            }
        }
    }
    completed
}

fn restricted(item: &Value) -> bool {
    ["isAccessibleForFree", "isPublic", "isFree"]
        .iter()
        .any(|key| item.get(*key).is_some_and(|flag| flag != true))
        || item.get("visibility").is_some_and(|v| v != "public")
        || [
            "isPrivate",
            "private",
            "isDraft",
            "isPreview",
            "isHidden",
            "isPremium",
            "isPaywalled",
            "requiresLogin",
            "requiresSubscription",
        ]
        .iter()
        .any(|key| item.get(*key).is_some_and(|flag| flag != false))
}

fn restricted_article(item: &Value) -> bool {
    restricted(item)
        || match &item["hasPart"] {
            Value::Array(parts) => parts.iter().any(restricted),
            part => restricted(part),
        }
}

// Ignore arbitrary app state, recommendations and user data. Only accept an
// explicitly public, titled article from the page's own Next.js payload.
fn next_article(html: &Html, title: &str) -> Option<String> {
    let selector =
        Selector::parse("script#__NEXT_DATA__[type='application/json']:not([src])").ok()?;
    let mut scripts = html.select(&selector);
    let script = scripts.next()?;
    if scripts.next().is_some() || !eligible_source(script) {
        return None;
    }
    let raw = script.text().next().filter(|s| s.len() <= 192 * 1024)?;
    let data = serde_json::from_str::<Value>(raw).ok()?;
    let props = &data["props"]["pageProps"];
    let entry = match (props.get("article"), props.get("post")) {
        (Some(item), None) | (None, Some(item)) => item,
        _ => return None,
    };
    let heading = entry
        .get("headline")
        .or_else(|| entry.get("title"))?
        .as_str()?;
    if !clean(heading, 140).eq_ignore_ascii_case(title)
        || restricted(&data)
        || restricted(&data["props"])
        || restricted(props)
        || restricted_article(entry)
        || entry
            .get("status")
            .is_some_and(|status| status != "published")
        || !(entry["isAccessibleForFree"] == true
            || (entry["visibility"] == "public" && entry["status"] == "published"))
    {
        return None;
    }
    let raw = entry
        .get("articleBody")
        .or_else(|| entry.get("body"))?
        .as_str()?;
    plain_body(title, raw)
}

fn plain_body(title: &str, raw: &str) -> Option<String> {
    if raw.contains('<') {
        return None;
    }
    let body = clean(raw, LIMIT);
    if wall(&body) || body.eq_ignore_ascii_case(title) {
        return None;
    }
    compose(title, &body)
}

fn compose(title: &str, body: &str) -> Option<String> {
    // Deduplicate only inside the best candidate. A repeated mobile teaser
    // outside it must not remove the actual first paragraph from an article.
    let mut seen = HashSet::new();
    let lines = body.lines().filter(|line| seen.insert(*line));
    let text: String = lines
        .flat_map(|line| line.chars().chain(['\n']))
        .take(LIMIT.saturating_sub(title.chars().count() + 1))
        .collect();
    if text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .take(24)
        .count()
        < 24
    {
        return None;
    }
    Some(format!("{title}\n{}", text.trim_end()))
}

pub fn extract(html: &Html, title: &str, schema: Option<&Value>) -> Option<String> {
    if wall(title) || schema.is_some_and(restricted_article) {
        return None;
    }
    if let Some(body) = visible_prose(html, title, &HashSet::new()).ok()? {
        return Some(body);
    }
    let segments = completed_segments(html);
    if !segments.is_empty()
        && let Some(body) = visible_prose(html, title, &segments).ok()?
    {
        return Some(body);
    }
    if let Some(item) = schema
        && item["isAccessibleForFree"] == true
        && item
            .get("headline")
            .or_else(|| item.get("name"))
            .and_then(Value::as_str)
            .is_none_or(|h| clean(h, 140).eq_ignore_ascii_case(title))
        && let Some(body) = item["articleBody"]
            .as_str()
            .and_then(|s| plain_body(title, s))
    {
        return Some(body);
    }
    next_article(html, title)
}

fn gate_marker(el: ElementRef<'_>) -> bool {
    if el.value().name() == "h1" && gated(&snippet(el).to_ascii_lowercase()) {
        return true;
    }
    let marker = |s: &str| {
        matches!(
            s,
            "paywall" | "login-wall" | "paywall-wrapper" | "challenge-form" | "captcha-form"
        )
    };
    (el.attr("id").is_some_and(marker)
        || el
            .attr("class")
            .is_some_and(|s| s.split_ascii_whitespace().any(marker)))
        && !hidden(el, false)
}

fn visible_prose(
    html: &Html,
    title: &str,
    segments: &HashSet<String>,
) -> Result<Option<String>, AccessGate> {
    let mut prose = Prose::default();
    let mut best = (0, 0);
    let mut range = 0..0;
    // Iterative traversal keeps deeply nested pages off the call stack. Record the
    // offset and score on entry, then evaluate each subtree in constant time on exit.
    let mut stack = vec![(html.root_element().children(), false, false, None)];
    while let Some((children, link, _, _)) = stack.last_mut() {
        let in_link = *link;
        let Some(node) = children.next() else {
            let (_, _, block, section) = stack.pop().unwrap();
            if block {
                prose.flush(title)?;
            }
            if let Some((rank, start, score)) = section {
                let weight = prose.score - score;
                if weight >= 24 && (rank, weight) > best {
                    best = (rank, weight);
                    range = start..prose.text.len();
                }
            }
            continue;
        };
        if let Some(text) = node.value().as_text() {
            prose.line.push_str(text);
            if !in_link {
                prose.plain += text.chars().filter(|ch| ch.is_alphanumeric()).count();
            }
        } else if let Some(el) = ElementRef::wrap(node) {
            if gate_marker(el) {
                return Err(AccessGate);
            }
            let completed =
                el.value().name() == "div" && el.attr("id").is_some_and(|id| segments.contains(id));
            if stack.len() >= MAX_DEPTH || el.value().name() == "h1" || excluded(el, completed) {
                continue;
            }
            let tag = el.value().name();
            let rank = if completed { 2 } else { priority(el) };
            let block = rank > 0
                || matches!(
                    tag,
                    "div"
                        | "section"
                        | "p"
                        | "br"
                        | "pre"
                        | "li"
                        | "h2"
                        | "h3"
                        | "h4"
                        | "h5"
                        | "h6"
                        | "blockquote"
                        | "tr"
                        | "td"
                        | "figcaption"
                );
            if block {
                prose.flush(title)?;
            }
            let section = (rank > 0).then_some((rank, prose.text.len(), prose.score));
            stack.push((el.children(), in_link || tag == "a", block, section));
        }
    }
    Ok(compose(title, &prose.text[range]))
}
