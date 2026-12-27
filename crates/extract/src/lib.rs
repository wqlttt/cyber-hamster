use serde::{Deserialize, Serialize};

/// Text associated with the original post. Never a reference to a playable stream.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VideoInfo {
    pub caption: Option<String>,
    pub author: Option<String>,
    pub from_share: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Metadata {
    pub url: String,
    pub site: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub tags: Vec<String>,
    pub image: Option<String>,
    /// A resolved article can override a tentative video short link on later reads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub confirmed_page: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoInfo>,
}

impl Metadata {
    /// A site description is lower fidelity than a page body. Only use this on
    /// fresh HTTP metadata, never on a user-edited title or as article text.
    pub fn public_intro(&self) -> Option<String> {
        let title = self.title.trim();
        let intro = self.description.trim();
        if self.video.is_some()
            || title.is_empty()
            || intro.eq_ignore_ascii_case(title)
            || intro.chars().filter(|c| c.is_alphanumeric()).count() < 12
            || article::wall(title)
            || article::wall(intro)
        {
            return None;
        }
        Some(format!("{title}\n{intro}"))
    }
}

mod article;
mod html;
mod net;
mod rules;
mod share;

pub use net::{check_link, fetch_image};

/// Parse Netscape-style bookmark files as inert text. Leave unsupported schemes
/// visible in the preview so users can see why they are being skipped.
pub fn bookmark_links(input: &str) -> Vec<(String, String)> {
    let document = scraper::Html::parse_document(input);
    let selector = scraper::Selector::parse("a[href]").expect("valid selector");
    document
        .select(&selector)
        .take(2001)
        .map(|link| {
            (
                link.value().attr("href").unwrap_or_default().to_string(),
                clean(&link.text().collect::<String>(), 500),
            )
        })
        .collect()
}

#[test]
fn imports_browser_bookmarks_without_executing_markup() {
    let links = bookmark_links(
        r#"<DL><p><DT><A HREF="https://example.com/?a=1&amp;b=2">Code &amp; <b>Art</b></A>
    <script>fetch("https://hidden.example")</script><DT><A HREF='javascript:void(0)'>skip</A></DL>"#,
    );
    assert_eq!(
        links,
        [
            ("https://example.com/?a=1&b=2".into(), "Code & Art".into()),
            ("javascript:void(0)".into(), "skip".into())
        ]
    );
}
pub use share::identify_share;

pub fn is_ambiguous_short_link(input: &str) -> bool {
    net::parse(input).is_ok_and(|url| {
        matches!(
            url.host_str(),
            Some("b23.tv" | "v.douyin.com" | "vm.tiktok.com" | "vt.tiktok.com")
        )
    })
}

fn clean(text: &str, limit: usize) -> String {
    let mut value = String::new();
    let mut space = false;
    for chr in text.chars().take(limit * 8) {
        if chr.is_whitespace() {
            space = !value.is_empty();
        } else if !chr.is_control()
            && !matches!(chr, '\u{200b}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        {
            if space {
                value.push(' ');
            }
            value.push(chr);
            space = false;
        }
    }
    value
        .chars()
        .take(limit)
        .collect::<String>()
        .trim_end()
        .into()
}

/// Offline detection for clipboard suggestions. Does not contact a website.
pub fn identify(input: &str) -> Result<Metadata, String> {
    let url = match input.split_once("复制此链接") {
        Some((raw, suffix)) if !suffix.contains("://") => {
            let url = net::parse(raw)?;
            if matches!(rules::site_rule(&url), Some(("抖音", _, _)))
                && rules::baseline(&url).video.is_some()
            {
                url
            } else {
                net::parse(input)?
            }
        }
        _ => net::parse(input)?,
    };
    let mut metadata = rules::baseline(&url);
    rules::classify(&mut metadata, &[]);
    Ok(metadata)
}

/// Enrich a confirmed bookmark. Preserve its original URL across short-link redirects.
pub async fn enrich(input: &str) -> Result<Metadata, String> {
    enrich_impl(input, false).await.map(|(data, _)| data)
}

/// Prepare up to 12,000 characters (title and prose) for a summary. Keep this
/// temporary text separate from persistent bookmark metadata. No usable body
/// means no summary input, even if the page provided a title or description.
pub async fn enrich_with_text(input: &str) -> Result<(Metadata, Option<String>), String> {
    enrich_impl(input, true).await
}

async fn enrich_impl(input: &str, with_text: bool) -> Result<(Metadata, Option<String>), String> {
    let url = net::parse(input)?;
    let page = net::page(url.clone()).await?;
    let (mut metadata, text) = tokio::task::spawn_blocking(move || html::parse(page, with_text))
        .await
        .map_err(|_| "无法分析网页内容")??;
    metadata.url = url.into();
    Ok((metadata, text))
}

#[cfg(test)]
mod tests;
