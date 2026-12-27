//! The HTTP client only receives approved socket addresses, including after redirects.
//! A DNS preflight alone would leave a second lookup open to rebinding.
use std::{
    net::{IpAddr, Ipv4Addr},
    sync::{Arc, OnceLock},
    time::Duration,
};

use reqwest::{
    Client, Response,
    dns::{Addrs, Name, Resolve, Resolving},
    header::{ACCEPT, ACCEPT_LANGUAGE, CONTENT_TYPE, LOCATION},
    redirect::Policy,
};
use tokio::time::timeout;
use url::{Host, Url};

const BAD_LINK: &str = "请粘贴一个完整的 http 或 https 链接";
const UNSAFE_LINK: &str = "不支持本机、局域网或保留地址";
const MAX_URL: usize = 8192;
const MAX_IMAGE: usize = 4 * 1024 * 1024;
const MAX_HTML: usize = 1024 * 1024;

pub fn parse(input: &str) -> Result<Url, String> {
    let input = input.trim();
    if input.len() > MAX_URL
        || input.contains(['\\', '\u{202e}'])
        || input.contains(char::is_whitespace)
        || input.contains(char::is_control)
        || !input.split_once("://").is_some_and(|(scheme, rest)| {
            matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
                && !rest.starts_with('/')
        })
    {
        return Err(BAD_LINK.into());
    }
    // A second scheme pasted after prose or a Chinese separator is not part
    // of the first URL. A nested parameter such as ?next=https://... is valid.
    let lower = input.to_ascii_lowercase();
    for (at, _) in lower
        .match_indices("http://")
        .chain(lower.match_indices("https://"))
    {
        if at != 0 {
            let prefix = &input[..at];
            if !prefix.ends_with('=')
                || !prefix.contains(['?', '#'])
                || prefix
                    .rsplit(['?', '#'])
                    .next()
                    .is_some_and(|query| query.contains(['，', '。', '！', '？', '；', '、']))
            {
                return Err("检测到多个链接，请一次只粘贴一个网址。".into());
            }
        }
    }
    let url = Url::parse(input).map_err(|_| BAD_LINK)?;
    check(&url)?;
    Ok(url)
}

fn check(url: &Url) -> Result<(), String> {
    if url.as_str().len() > MAX_URL
        || !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(BAD_LINK.into());
    }
    let allowed = match url.host() {
        Some(Host::Domain(domain)) => {
            let domain = domain.trim_end_matches('.');
            domain.contains('.')
                && !domain.split('.').any(str::is_empty)
                && ![
                    "localhost",
                    "local",
                    "lan",
                    "internal",
                    "home.arpa",
                    "localdomain",
                ]
                .iter()
                .any(|suffix| domain == *suffix || domain.ends_with(&format!(".{suffix}")))
        }
        Some(Host::Ipv4(ip)) => public(ip.into(), false),
        Some(Host::Ipv6(ip)) => public(ip.into(), false),
        None => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(UNSAFE_LINK.into())
    }
}

fn public(ip: IpAddr, https_dns: bool) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            // Some transparent proxies return synthetic benchmark-range DNS answers
            // for all domains. Only permit those behind HTTPS hostname verification.
            if matches!((a, b), (198, 18 | 19)) {
                return https_dns;
            }
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || matches!((a, b, c), (192, 0, 0) | (192, 88, 99))
                || ip == Ipv4Addr::new(168, 63, 129, 16))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            // Global unicast only. Exclude protocol, documentation and 6to4 ranges.
            (0x2000..0x4000).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0x0fff)
                )
        }
    }
}

struct PublicDns {
    https: bool,
}

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        let https = self.https;
        Box::pin(async move {
            let addresses = tokio::net::lookup_host((name.as_str().to_owned(), 0))
                .await?
                .filter(move |addr| public(addr.ip(), https));
            Ok(Box::new(addresses) as Addrs)
        })
    }
}

fn client(https: bool) -> Result<Client, String> {
    // Separate pools retain the transport-specific DNS rules across redirects.
    static HTTPS: OnceLock<Client> = OnceLock::new();
    static HTTP: OnceLock<Client> = OnceLock::new();
    let pool = if https { &HTTPS } else { &HTTP };
    if let Some(client) = pool.get() {
        return Ok(client.clone());
    }
    let client = Client::builder()
        .pool_max_idle_per_host(2)
        .pool_idle_timeout(Duration::from_secs(30))
        .no_proxy()
        .dns_resolver(Arc::new(PublicDns { https }))
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .user_agent(concat!(
            "CyberHamster/",
            env!("CARGO_PKG_VERSION"),
            " (personal bookmark preview)"
        ))
        .build()
        .map_err(|_| "无法创建网络连接")?;
    Ok(pool.get_or_init(|| client).clone())
}

/// Also applied at each redirect and for untrusted poster URLs.
pub(crate) fn video_file(url: &Url) -> bool {
    let path = percent_encoding::percent_decode_str(url.path()).decode_utf8_lossy();
    path.trim_end_matches('/')
        .rsplit_once('.')
        .is_some_and(|(_, ext)| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "mp4"
                    | "mov"
                    | "m4v"
                    | "webm"
                    | "mkv"
                    | "avi"
                    | "flv"
                    | "wmv"
                    | "mpeg"
                    | "mpg"
                    | "3gp"
                    | "m3u8"
                    | "mpd"
                    | "m4s"
                    | "ogv"
                    | "m2ts"
            )
        })
}

async fn request(mut url: Url, image: bool, probe: bool) -> Result<Response, String> {
    let mut https = url.scheme() == "https";
    let mut client = client(https)?;
    let accept = if image {
        "image/jpeg,image/png,image/webp,image/gif"
    } else {
        "text/html,application/xhtml+xml,application/pdf;q=0.9,image/*;q=0.5"
    };
    for _ in 0..=5 {
        if video_file(&url) {
            return Err("仅保留视频链接，不下载视频文件".into());
        }
        let response = client
            .get(url.clone())
            .header(ACCEPT, accept)
            .header(ACCEPT_LANGUAGE, "zh-CN,zh;q=0.9,en;q=0.7")
            .send()
            .await
            .map_err(|_| "无法连接这个网站")?;
        if response.status().is_success() || (probe && !response.status().is_redirection()) {
            return Ok(response);
        }
        if !response.status().is_redirection() {
            return Err(format!("网站返回错误 {}", response.status().as_u16()));
        }
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|value| value.to_str().ok())
            .ok_or("无效的网页跳转")?;
        url = url.join(location).map_err(|_| "无效的网页跳转")?;
        check(&url)?;
        if https && url.scheme() != "https" {
            return Err("网站跳转到了不安全的链接".into());
        }
        if !https && url.scheme() == "https" {
            https = true;
            client = self::client(true)?;
        }
    }
    Err("网站跳转次数过多".into())
}

fn health(code: u16) -> &'static str {
    match code {
        200..=299 => "ok",
        404 | 410 => "gone",
        401 | 403 | 407 | 429 | 451 => "restricted",
        _ => "unknown",
    }
}

/// Follow the same public-only redirect policy as a preview. Many sites reject
/// HEAD, so send GET but drop the response without reading or storing its body.
pub async fn check_link(input: &str) -> &'static str {
    let Ok(url) = parse(input) else {
        return "unknown";
    };
    match timeout(Duration::from_secs(12), request(url, false, true)).await {
        Ok(Ok(response)) => health(response.status().as_u16()),
        _ => "unknown",
    }
}

#[tokio::test]
async fn only_explicit_missing_pages_are_reported_as_gone() {
    for status in [401, 403, 429, 451] {
        assert_eq!(health(status), "restricted");
    }
    assert_eq!(health(404), "gone");
    assert_eq!(health(410), "gone");
    assert_eq!(health(200), "ok");
    assert_eq!(health(500), "unknown");
    for input in [
        "http://127.0.0.1/",
        "https://example.com/movie.mp4",
        "file:///data",
    ] {
        assert_eq!(check_link(input).await, "unknown");
    }
}

pub struct Page {
    pub url: Url,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

fn content_type(response: &Response) -> String {
    response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

/// A cover only uses the first frame. Keep the complete canvas, animation
/// header and first padded frame. Unknown layouts and files requiring trailing
/// metadata fall back to the normal bounded download.
/// [WebP container format](https://developers.google.com/speed/webp/docs/riff_container)
fn webp_cover_len(bytes: &[u8]) -> Option<usize> {
    let size = |at: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    const ANIMATION: u8 = 0x02;
    const METADATA: u8 = 0x0c; // EXIF and XMP may follow the last frame.
    if !bytes.starts_with(b"RIFF")
        || bytes.get(8..16)? != b"WEBPVP8X"
        || size(16)? != 10
        || bytes.get(20)? & (ANIMATION | METADATA) != ANIMATION
    {
        return None;
    }
    let file_len = size(4)?.checked_add(8)?;
    let mut offset = 30; // RIFF header + VP8X chunk
    if bytes.get(offset..offset + 4)? == b"ICCP" {
        let len = size(offset + 4)?;
        if len > MAX_IMAGE {
            return None;
        }
        offset += 8 + len + (len & 1);
    }
    if bytes.get(offset..offset + 4)? != b"ANIM" || size(offset + 4)? != 6 {
        return None;
    }
    offset += 14;
    if bytes.get(offset..offset + 4)? != b"ANMF" {
        return None;
    }
    let frame = size(offset + 4)?;
    if !(32..=MAX_IMAGE).contains(&frame) {
        return None;
    }
    let end = offset + 8 + frame + (frame & 1);
    (end <= bytes.len() && end < file_len).then_some(end)
}

fn finish_webp_cover(bytes: &mut Vec<u8>) -> bool {
    let Some(len) = webp_cover_len(bytes) else {
        return false;
    };
    bytes.truncate(len);
    bytes[4..8].copy_from_slice(&((len - 8) as u32).to_le_bytes());
    true
}

async fn read(mut response: Response, image: bool) -> Result<Vec<u8>, String> {
    let limit = if image { MAX_IMAGE } else { MAX_HTML };
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "读取内容失败")? {
        let left = limit - bytes.len();
        if chunk.len() > left {
            if image {
                return Err("图片超过 4 MB".into());
            }
            bytes.extend_from_slice(&chunk[..left]);
            break;
        }
        bytes.extend_from_slice(&chunk);
        if image && finish_webp_cover(&mut bytes) {
            break;
        }
    }
    Ok(bytes)
}

pub async fn page(url: Url) -> Result<Page, String> {
    timeout(Duration::from_secs(12), async {
        let response = request(url, false, false).await?;
        let url = response.url().clone();
        let content_type = content_type(&response);
        let mime = content_type.split(';').next().unwrap_or_default().trim();
        let bytes = match mime {
            "text/html" | "application/xhtml+xml" => read(response, false).await?,
            "application/pdf" | "image/png" | "image/jpeg" | "image/webp" | "image/gif" => {
                Vec::new()
            }
            _ => return Err("此类型的链接暂无网页预览".into()),
        };
        Ok(Page {
            url,
            content_type,
            bytes,
        })
    })
    .await
    .map_err(|_| "读取网页超时")?
}

/// Download a raster preview without cookies, scripts or arbitrary redirected requests.
pub async fn fetch_image(input: &str) -> Result<Vec<u8>, String> {
    let url = parse(input)?;
    if url.scheme() != "https" {
        return Err("预览图需要 HTTPS 链接".into());
    }
    timeout(Duration::from_secs(20), async {
        let response = request(url, true, false).await?;
        if !content_type(&response).starts_with("image/") {
            return Err("无效的图片类型".into());
        }
        if response
            .content_length()
            .is_some_and(|n| n > MAX_IMAGE as u64)
        {
            return Err("图片超过 4 MB".into());
        }
        let bytes = read(response, true).await?;
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || bytes.starts_with(&[0xff, 0xd8, 0xff])
            || bytes.starts_with(b"GIF87a")
            || bytes.starts_with(b"GIF89a")
            || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        {
            Ok(bytes)
        } else {
            Err("无法识别预览图".into())
        }
    })
    .await
    .map_err(|_| "读取图片超时")?
}

#[test]
fn webp_cover_stops_at_a_complete_frame_and_remains_decodable() {
    fn chunk(buf: &mut Vec<u8>, tag: &[u8; 4], body: &[u8]) {
        buf.extend_from_slice(tag);
        buf.extend_from_slice(&(body.len() as u32).to_le_bytes());
        buf.extend_from_slice(body);
        if body.len() % 2 == 1 {
            buf.push(0);
        }
    }
    // Encode a known still and put two copies into an animated WebP.
    let pixels = image::RgbaImage::from_pixel(80, 40, image::Rgba([32, 64, 192, 255]));
    let mut still = std::io::Cursor::new(Vec::new());
    pixels
        .write_to(&mut still, image::ImageFormat::WebP)
        .unwrap();
    let still = still.into_inner();
    assert_eq!(webp_cover_len(&still), None);
    let mut buf = b"RIFF\0\0\0\0WEBP".to_vec();
    chunk(&mut buf, b"VP8X", &[2, 0, 0, 0, 79, 0, 0, 39, 0, 0]);
    chunk(&mut buf, b"ANIM", &[0; 6]);
    let mut frame = vec![0, 0, 0, 0, 0, 0, 79, 0, 0, 39, 0, 0, 50, 0, 0, 0];
    frame.extend_from_slice(&still[12..]);
    chunk(&mut buf, b"ANMF", &frame);
    let end = buf.len();
    chunk(&mut buf, b"ANMF", &frame);
    let size = (buf.len() - 8) as u32;
    buf[4..8].copy_from_slice(&size.to_le_bytes());
    for n in 0..end {
        assert_eq!(webp_cover_len(&buf[..n]), None);
    }
    assert_eq!(webp_cover_len(&buf[..end]), Some(end));
    let mut metadata = buf.clone();
    metadata[20] |= 0x08;
    assert!(!finish_webp_cover(&mut metadata));
    metadata[20] = 2;
    metadata[48..52].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(!finish_webp_cover(&mut metadata));
    assert!(finish_webp_cover(&mut buf));
    assert_eq!(buf.len(), end);
    assert_eq!(image::load_from_memory(&buf).unwrap().into_rgba8(), pixels);
}
