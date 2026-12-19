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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<VideoInfo>,
}

mod article;
mod html;
mod net;
mod rules;
mod share;

pub use net::fetch_image;
pub use share::identify_share;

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
    let url = net::parse(input)?;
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
