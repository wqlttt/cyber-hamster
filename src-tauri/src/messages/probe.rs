//! Explicit, bounded diagnostics. No bookmarks, profile prompts or model output
//! are shown in the report. A random challenge verifies the tool round trip.
use super::{
    Failure, Provider, Reader, answer, append_result, client_call, insufficient, send,
    summary_request,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const URL: &str = "https://example.com/";
const TOOL: &str = "read_bookmark";

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Probe {
    Basic,
    Web,
    Client,
}

#[derive(Serialize, Debug)]
pub struct Report {
    pub passed: bool,
    pub detail: String,
}

pub async fn run(p: &Provider, key: &str, probe: Probe) -> Result<Report, String> {
    let result = match probe {
        Probe::Basic => basic(p, key).await,
        Probe::Web => web(p, key).await,
        Probe::Client => client(p, key).await,
    };
    match result {
        Ok(detail) => Ok(Report {
            passed: true,
            detail: detail.into(),
        }),
        Err(Failure::Stop(s)) => Err(s),
        Err(err) => Ok(Report {
            passed: false,
            detail: err.into(),
        }),
    }
}

async fn query(p: &Provider, key: &str, request: Value) -> Result<Value, Failure> {
    let (message, streamed) = send(p, key, request).await?;
    if p.stream != streamed {
        return Err(if streamed {
            "服务实际返回了流式数据。"
        } else {
            "服务实际返回了非流式数据。"
        }
        .into());
    }
    Ok(message)
}

async fn basic(p: &Provider, key: &str) -> Result<&'static str, Failure> {
    let reply = query(
        p,
        key,
        json!({
            "model":p.model,"max_tokens":128,"messages":[{"role":"user","content":"只回复 OK。"}]
        }),
    )
    .await?;
    let text = answer(&reply, None)?;
    if !text
        .trim_end_matches(['.', '。'])
        .eq_ignore_ascii_case("OK")
    {
        return Err("已连接，未按要求回复 OK。".into());
    }
    Ok("消息正常")
}

async fn web(p: &Provider, key: &str) -> Result<&'static str, Failure> {
    let mut p = p.clone();
    p.mode = "web_fetch".into();
    p.prompt.clear();
    let (request, expected) = summary_request(&p, URL, None)?;
    let (page, reader) = expected.ok_or("测试网址无效")?;
    let reply = query(&p, key, request).await?;
    if reader == Reader::Anthropic && client_call(&reply, "web_fetch", Some(&page))?.is_some() {
        return Ok("需应用代读");
    }
    let text = answer(&reply, Some((&page, reader)))?;
    if insufficient(&text) {
        return Err("读取结果没有可用正文。".into());
    }
    Ok("服务端已读取")
}

async fn client(p: &Provider, key: &str) -> Result<&'static str, Failure> {
    let mut request = json!({
        "model":p.model,"max_tokens":512,
        "tools":[{"name":TOOL,"description":"读取当前收藏的测试内容，无参数。",
                  "input_schema":{"type":"object","properties":{},"additionalProperties":false}}],
        "messages":[{"role":"user","content":"请调用一次 read_bookmark 获取测试内容，仅回复工具返回的验证码。不要猜测。"}]
    });
    let first = query(p, key, request.clone()).await?;
    let call = client_call(&first, TOOL, None)?.ok_or("未收到客户端工具请求。")?;
    let token = uuid::Uuid::new_v4().simple().to_string();
    let code = &token[..10];
    append_result(&mut request, &first, &call, json!(format!("验证码 {code}")))?;
    let result = query(p, key, request).await?;
    if !answer(&result, None)?.contains(code) {
        return Err("工具结果已回传，模型未返回正确验证码。".into());
    }
    Ok("回传验证通过")
}
