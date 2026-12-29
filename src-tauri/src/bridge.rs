//! Loopback-only HTTP bridge for the companion browser extension.
//! Every endpoint except `/ping` requires the per-install connection code.
use crate::{
    enrich_later, notify,
    store::{self, Library, bridge::SyncRequest},
};
use serde_json::{Value, json};
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

const MAX_BODY: usize = 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(10);

pub fn start(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let addr = format!("127.0.0.1:{}", store::bridge::BRIDGE_PORT);
        let listener = match TcpListener::bind(&addr).await {
            Ok(listener) => listener,
            Err(_) => return,
        };
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let app = app.clone();
            tokio::spawn(async move {
                let _ = handle(app, stream).await;
            });
        }
    });
}

struct Request {
    method: String,
    path: String,
    query: String,
    token: Option<String>,
    version: Option<String>,
    body: Vec<u8>,
}

async fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find(&buf, b"\r\n\r\n") {
            break pos;
        }
        if buf.len() > 64 * 1024 {
            return None;
        }
        let n = tokio::time::timeout(READ_TIMEOUT, stream.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split_whitespace();
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (target, String::new()),
    };
    let mut length = 0usize;
    let mut token = None;
    let mut version = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.parse().unwrap_or(0),
            "authorization" => token = value.strip_prefix("Bearer ").map(str::to_owned),
            "x-ch-token" => token = Some(value.to_string()),
            "x-ch-version" => version = Some(value.to_string()),
            _ => {}
        }
    }
    if length > MAX_BODY {
        return None;
    }
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < length {
        let n = tokio::time::timeout(READ_TIMEOUT, stream.read(&mut chunk))
            .await
            .ok()?
            .ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(length);
    Some(Request {
        method,
        path,
        query,
        token,
        version,
        body,
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

async fn respond(stream: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let text = body.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Authorization, Content-Type, X-CH-Token, X-CH-Version\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        text.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(text.as_bytes()).await?;
    stream.shutdown().await
}

async fn respond_html(stream: &mut TcpStream, status: u16, html: &str) -> std::io::Result<()> {
    let reason = if status == 200 { "OK" } else { "Error" };
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        html.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(html.as_bytes()).await?;
    stream.shutdown().await
}

const PAIR_PAGE: &str = r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>连接赛博仓鼠扩展</title>
<style>
  body { margin:0; min-height:100vh; display:grid; place-items:center; background:#f6f9fc; color:#142c48;
    font:15px/1.7 -apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Microsoft YaHei UI", sans-serif; }
  main { max-width:420px; padding:28px 32px; background:#fff; border:1px solid #dae6f1; border-radius:16px; text-align:center; }
  h1 { margin:0 0 10px; font-size:19px; }
  p { margin:8px 0; color:#405976; font-size:14px; }
  #pair-status.ok { color:#2f9e6f; }
  #pair-status.error { color:#be3846; }
  small { display:block; margin-top:14px; color:#607289; font-size:12px; }
</style></head>
<body><main>
  <h1>连接赛博仓鼠扩展</h1>
  <p id="pair-status">正在连接浏览器扩展…</p>
  <small>如果页面长时间没有反应，请确认已安装并启用「赛博仓鼠 · 网页收藏」扩展。</small>
</main>
<script>
  setTimeout(function () {
    var el = document.getElementById('pair-status');
    if (el && el.textContent.indexOf('正在连接') !== -1) {
      el.textContent = '未检测到浏览器扩展，请先安装并启用扩展后，再从桌面端重新打开此页面。';
      el.className = 'error';
    }
  }, 2500);
</script>
</body></html>"#;

async fn handle(app: AppHandle, mut stream: TcpStream) -> std::io::Result<()> {
    let Some(request) = read_request(&mut stream).await else {
        return respond(&mut stream, 400, &json!({"error":"请求格式有误"})).await;
    };
    if request.method == "OPTIONS" {
        return respond(&mut stream, 200, &json!({"ok":true})).await;
    }
    if request.path == "/ping" && request.method == "GET" {
        let payload = json!({
            "app": "cyber-hamster",
            "version": env!("CARGO_PKG_VERSION"),
            "port": store::bridge::BRIDGE_PORT,
        });
        return respond(&mut stream, 200, &payload).await;
    }
    // `/pair` is a local page opened by the desktop app. It carries the token
    // in the URL fragment (never sent to this server); the extension content
    // script reads it and saves it. This endpoint itself is public so the page
    // can load before pairing, but it exposes no data.
    if request.path == "/pair" && request.method == "GET" {
        return respond_html(&mut stream, 200, PAIR_PAGE).await;
    }
    let db = app.state::<Library>();
    let expected = match db.bridge_token() {
        Ok(token) => token,
        Err(error) => return respond(&mut stream, 500, &json!({"error": error})).await,
    };
    let authorized = request
        .token
        .as_deref()
        .is_some_and(|token| constant_time_eq(token.as_bytes(), expected.as_bytes()));
    if !authorized {
        return respond(
            &mut stream,
            401,
            &json!({"error":"连接码无效，请在赛博仓鼠设置中重新复制"}),
        )
        .await;
    }
    let _ = db.bridge_touch(request.version.as_deref());

    match (request.method.as_str(), request.path.as_str()) {
        ("GET", "/status") => match db.bridge_status() {
            Ok(status) => respond(&mut stream, 200, &json!(status)).await,
            Err(error) => respond(&mut stream, 500, &json!({"error": error})).await,
        },
        ("POST", "/save") => {
            let Ok(input) = serde_json::from_slice::<SaveInput>(&request.body) else {
                return respond(&mut stream, 400, &json!({"error":"请求内容有误"})).await;
            };
            match db.extension_save(&input.url, input.title.as_deref(), &input.note, &input.tags) {
                Ok((saved, page, id)) => {
                    if let Some(task) = page
                        && let Ok(item) = db.get(id)
                    {
                        let job = crate::ai::new_bookmark(&app, &item, &task);
                        let organization = crate::ai::new_organization(&app, item.id, &task);
                        enrich_later(app.clone(), task, saved.item.url.clone(), job, organization);
                    }
                    notify(&app, id);
                    respond(&mut stream, 200, &json!(saved)).await
                }
                Err(error) => respond(&mut stream, 400, &json!({"error": error})).await,
            }
        }
        ("POST", "/sync") => {
            let Ok(input) = serde_json::from_slice::<SyncRequest>(&request.body) else {
                return respond(&mut stream, 400, &json!({"error":"请求内容有误"})).await;
            };
            match db.extension_sync(input) {
                Ok(result) => {
                    for &id in &result.changed {
                        notify(&app, id);
                    }
                    respond(&mut stream, 200, &json!(result)).await
                }
                Err(error) => respond(&mut stream, 400, &json!({"error": error})).await,
            }
        }
        ("POST", "/delete") => {
            let Ok(input) = serde_json::from_slice::<DeleteInput>(&request.body) else {
                return respond(&mut stream, 400, &json!({"error":"请求内容有误"})).await;
            };
            match db.extension_delete(&input.url) {
                Ok(id) => {
                    if let Some(id) = id {
                        notify(&app, id);
                    }
                    respond(
                        &mut stream,
                        200,
                        &json!({"ok": true, "deleted": id.is_some()}),
                    )
                    .await
                }
                Err(error) => respond(&mut stream, 400, &json!({"error": error})).await,
            }
        }
        ("GET", "/bookmarks") => {
            let since = request
                .query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == "since")
                .and_then(|(_, value)| value.parse().ok())
                .unwrap_or(0);
            match db.extension_sync(SyncRequest {
                since,
                ..Default::default()
            }) {
                Ok(result) => respond(&mut stream, 200, &json!(result)).await,
                Err(error) => respond(&mut stream, 400, &json!({"error": error})).await,
            }
        }
        _ => respond(&mut stream, 404, &json!({"error":"接口不存在"})).await,
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[derive(serde::Deserialize)]
struct SaveInput {
    url: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(serde::Deserialize)]
struct DeleteInput {
    url: String,
}
