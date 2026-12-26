//! Extract public page prose from the DOM already used to read bookmark metadata.
use scraper::{ElementRef, Html, Selector};
use std::collections::HashSet;

use crate::clean;

const LIMIT: usize = 12_000;
const MAX_DEPTH: usize = 128;

// Larger is more specific. Each candidate is a slice into a single text buffer.
fn priority(el: ElementRef<'_>) -> u8 {
    let element = el.value();
    if matches!(
        element.id(),
        Some("mw-content-text" | "js_content" | "article_content" | "readme")
    ) || el.attr("itemprop") == Some("articleBody")
        || el.attr("class").is_some_and(|classes| {
            classes.split_ascii_whitespace().any(|s| {
                matches!(
                    s,
                    "article-content"
                        | "article-body"
                        | "entry-content"
                        | "post-content"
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
        Some("menu" | "navigation" | "dialog" | "banner" | "contentinfo" | "complementary")
    ) || (!completed && el.attr("hidden").is_some())
        || el.attr("inert").is_some()
        || el.attr("aria-hidden") == Some("true")
    {
        return true;
    }
    if let Some(style) = el.attr("style") {
        let mut css = style.to_ascii_lowercase();
        css.retain(|c| !c.is_ascii_whitespace());
        if css.contains("display:none") || css.contains("visibility:hidden") {
            return true;
        }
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
                            | "ads"
                            | "advertisement"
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

/// Fallback headings and lead paragraphs can contain embedded scripts and
/// hidden text. Apply the same exclusions before using one as a title.
pub fn snippet(element: ElementRef<'_>) -> String {
    if skip(element) {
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

pub(super) fn wall(line: &str) -> bool {
    let text = line.to_ascii_lowercase();
    [
        "verify you are human",
        "checking your browser",
        "enable javascript and cookies",
        "enable javascript to run this app",
        "enable javascript to continue",
        "sign in to continue",
        "log in to continue",
        "subscribe to continue",
        "accept all cookies",
        "we use cookies",
        "请完成验证",
        "完成安全验证",
        "点击验证",
        "登录后查看",
        "登录后继续",
        "扫码登录",
        "同意隐私政策",
        "环境异常",
        "滑动验证码",
    ]
    .iter()
    .any(|token| text.contains(token))
}

#[derive(Default)]
struct Prose {
    text: String,
    score: usize,
    line: String,
    plain: usize,
}

impl Prose {
    // Discard isolated link lists and navigation labels but retain links in sentences.
    fn flush(&mut self, title: &str) {
        if self.plain >= 6 {
            let line = clean(&self.line, LIMIT);
            if !line.is_empty() && !line.eq_ignore_ascii_case(title) && !wall(&line) {
                self.text.push_str(&line);
                self.text.push('\n');
                self.score += self.plain;
            }
        }
        self.line.clear();
        self.plain = 0;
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
                && !el.ancestors().filter_map(ElementRef::wrap).any(skip)
            {
                slots.insert(id);
            }
            continue;
        }
        if el
            .attr("type")
            .is_some_and(|t| !matches!(t, "text/javascript" | "application/javascript" | "module"))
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

pub fn extract(html: &Html, title: &str) -> Option<String> {
    if wall(title) {
        return None;
    }
    visible_prose(html, title, &HashSet::new()).or_else(|| {
        let segments = completed_segments(html);
        if segments.is_empty() {
            return None;
        }
        visible_prose(html, title, &segments)
    })
}

fn visible_prose(html: &Html, title: &str, segments: &HashSet<String>) -> Option<String> {
    let mut prose = Prose::default();
    let mut best = (0, 0);
    let mut range = 0..0;
    // Iterative traversal keeps deeply nested pages off the call stack. Record the
    // offset and score on entry, then evaluate each subtree in constant time on exit.
    let mut stack = vec![(html.root_element().children(), false, false, None)];
    while let Some((children, link, _, _)) = stack.last_mut() {
        let in_link = *link;
        let Some(node) = children.next() else {
            let (_, _, block, section) = stack.pop()?;
            if block {
                prose.flush(title)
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
                prose.flush(title)
            }
            let section = (rank > 0).then_some((rank, prose.text.len(), prose.score));
            stack.push((el.children(), in_link || tag == "a", block, section));
        }
    }
    if range.is_empty() {
        return None;
    }
    let text: String = title
        .chars()
        .chain(['\n'])
        .chain(prose.text[range].chars())
        .take(LIMIT)
        .collect();
    Some(text.trim_end().to_owned())
}
