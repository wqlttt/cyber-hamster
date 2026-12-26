//! Offline handling for the text produced by Douyin's share button.
use crate::{Metadata, VideoInfo, clean, identify, rules};

/// Accept a standalone URL or one recognizable Douyin video share. Never use
/// arbitrary clipboard text surrounding a URL as a caption.
pub fn identify_share(input: &str) -> Result<Metadata, String> {
    let input = input.trim();
    // A bare URL in a chat message can be followed immediately by a sentence.
    // Do not split Chinese path titles, embedded URL parameters or multiple links.
    if input.matches("://").count() == 1
        && let Some((url, tail)) = input.split_once(['，', '。', '！', '？', '；', '、'])
        && url.is_ascii()
        && (!input.contains(['?', '#'])
            || tail.is_empty()
            || ["点击", "打开", "请", "查看", "快来", "复制此链接"]
                .iter()
                .any(|s| tail.starts_with(s)))
        && let Ok(data) = identify(url)
    {
        return Ok(data);
    }
    let error = match identify(input) {
        Ok(data) => return Ok(data),
        Err(error) => error,
    };
    if input.len() > 16 * 1024 || input.matches("://").count() != 1 {
        return Err(error);
    }
    let lower = input.to_ascii_lowercase();
    let Some(start) = lower.find("https://").or_else(|| lower.find("http://")) else {
        return Err(error);
    };
    let (prefix, link) = input.split_at(start);
    let Some((author, text)) = post(prefix.trim()) else {
        return Err(error);
    };
    // Discard the share code, date and promotional instructions after the URL.
    let url = link
        .split("复制此链接")
        .next()
        .unwrap_or_default()
        .split(|c: char| c.is_whitespace() || "，。！？；、）】》”」".contains(c))
        .next()
        .unwrap_or_default();
    let mut data = identify(url)?;
    if data.site != "抖音" || data.video.is_none() {
        return Err(error);
    }
    let caption = clean(topics(text, &mut data), 500);
    let caption = caption
        .chars()
        .any(char::is_alphanumeric)
        .then_some(caption);
    if let Some(title) = &caption {
        data.title = clean(title, 140);
        rules::classify(&mut data, &[]);
    }
    data.video = Some(VideoInfo {
        author,
        caption,
        from_share: true,
    });
    Ok(data)
}

fn post(prefix: &str) -> Option<(Option<String>, &str)> {
    // Douyin may prepend a short sequence such as "6.32 x@Y.qn 04/09 gOx:/".
    let template = prefix.split_once("复制打开抖音");
    let text = if let Some((code, rest)) = template {
        if code.len() > 64
            || !code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c.is_whitespace() || ".:/@_-".contains(c))
            || !(rest.is_empty()
                || rest.starts_with("看看")
                || rest.starts_with(|c: char| c.is_whitespace() || "，,：:【".contains(c)))
        {
            return None;
        }
        let rest = rest.trim_start_matches(|c: char| c.is_whitespace() || "，,：:".contains(c));
        rest.strip_prefix("看看").unwrap_or(rest).trim_start()
    } else {
        // A truncated share can start with the full creator attribution.
        prefix.strip_prefix("看看")?
    };
    if let Some((name, caption)) = text
        .strip_prefix('【')
        .and_then(|s| s.split_once("的作品】"))
    {
        let name = name.trim().trim_start_matches('@').trim();
        if name.contains(['【', '】', '\n', '\r']) || name.chars().count() > 60 {
            return None;
        }
        let author = (!name.is_empty() && name != "我").then(|| clean(name, 60));
        return Some((author, caption.trim()));
    }
    template.map(|_| (None, text))
}

/// Keep hashtags in the middle of a sentence, but remove a trailing list of
/// topics from the title. Prefer the creator's tags to inferred ones.
pub(crate) fn topics<'a>(text: &'a str, data: &mut Metadata) -> &'a str {
    let mut cut = None;
    for (at, hash) in text.match_indices(['#', '＃']) {
        let rest = text[at + hash.len()..].trim_start();
        let topic = rest
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .next()
            .unwrap_or_default();
        let tail = rest[topic.len()..].trim_start();
        if !topic.is_empty() && topic.chars().count() <= 20 {
            rules::add_tag(data, topic);
            if tail.trim_matches(['.', '…']).is_empty() || tail.starts_with(['#', '＃']) {
                cut.get_or_insert(at);
                continue;
            }
        }
        cut = None;
    }
    text[..cut.unwrap_or(text.len())].trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_author_and_topics_survive_without_network() {
        let item = identify_share(concat!(
            "6.32 复制打开抖音，看看【@小张的作品】这里是做菜教程 #美食 #家常菜 ",
            "https://v.douyin.com/iAbcd12/ 03/23 abc:/"
        ))
        .unwrap();
        assert_eq!(item.url, "https://v.douyin.com/iAbcd12/");
        assert_eq!(item.title, "这里是做菜教程");
        assert_eq!(item.tags, ["短视频", "美食", "家常菜", "教程"]);
        let video = item.video.unwrap();
        assert!(video.from_share);
        assert_eq!(video.author.as_deref(), Some("小张"));
        assert_eq!(video.caption.as_deref(), Some("这里是做菜教程"));
    }

    #[test]
    fn multiline_share_without_creator_preserves_url_and_inline_topics() {
        let item = identify_share(concat!(
            "7.05 d@u.fh 05/09 gOx:/ 复制打开抖音,看看这台 #相机 怎么用\n＃ 摄影#相机\n",
            "HTTPS://www.douyin.com/video/123456?from=web。\n",
            "复制此链接，打开抖音搜索，直接观看视频！"
        ))
        .unwrap();
        assert_eq!(item.url, "https://www.douyin.com/video/123456?from=web");
        assert_eq!(item.title, "这台 #相机 怎么用");
        assert_eq!(item.tags, ["短视频", "相机", "摄影"]);
        assert!(item.video.unwrap().author.is_none());
    }

    #[test]
    fn truncated_share_without_spaces_omits_promotional_suffix() {
        let item = identify_share(concat!(
            "复制打开抖音，看看【松子的作品】窗台种番茄 #种植 ...",
            "https://v.douyin.com/AbCx/复制此链接，打开抖音搜索，直接观看视频！"
        ))
        .unwrap();
        assert_eq!(item.url, "https://v.douyin.com/AbCx/");
        assert_eq!(item.title, "窗台种番茄");
        assert_eq!(item.tags, ["短视频", "种植"]);
    }

    #[test]
    fn no_caption_invented_for_topics_or_plain_url() {
        let link = "https://www.iesdouyin.com/share/video/123456/";
        let plain = identify_share(link).unwrap().video.unwrap();
        assert!(!plain.from_share && plain.caption.is_none());
        let item = identify_share(&format!("看看【小李的作品】#日常 {link}")).unwrap();
        let video = item.video.unwrap();
        assert_eq!(video.author.as_deref(), Some("小李"));
        assert!(video.from_share && video.caption.is_none());
        assert_eq!(item.tags, ["短视频", "日常"]);
        assert_eq!(
            identify_share("https://example.com").unwrap().url,
            "https://example.com/"
        );
    }

    #[test]
    fn refuses_prose_ambiguous_or_unrelated_links() {
        for text in [
            "我今天看了这个视频 https://v.douyin.com/abc/",
            "复制打开抖音商城，立即抢购 https://v.douyin.com/abc/",
            "看看明天能不能再来 https://v.douyin.com/abc/",
            "私信内容 复制打开抖音，看看【某人的作品】标题 https://v.douyin.com/abc/",
            "复制打开抖音，看看【某人的作品】内容 https://v.douyin.com/abc/ HTTPS://example.com",
            "复制打开抖音，看看标题 https://v.douyin.com.example.org/abc/",
            "复制打开抖音，看看标题 https://user@v.douyin.com/abc/",
            "复制打开抖音，看看标题 https://www.douyin.com/user/abc",
            "复制打开抖音，看看标题 https://youtu.be/abc/",
        ] {
            assert!(identify_share(text).is_err(), "{text}");
        }
    }
}
