use super::*;
use probe::Probe;

fn tool(name: &str, input: Value) -> Value {
    json!({"type":"tool_use","name":name,"input":input,"id":"tc1"})
}
fn request_tool(block: Value) -> Value {
    json!({"stop_reason":"tool_use","content":[block]})
}
fn done(text: &str) -> Value {
    json!({"stop_reason":"end_turn","content":[{"type":"text","text":text}]})
}
fn only_intro() -> LocalPage {
    LocalPage {
        intro: Some("示例标题\n这是公开的设计工具与开发文档导航。".into()),
        ..Default::default()
    }
}
fn relay() -> (Provider, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut p = profile(&format!("http://{}", listener.local_addr().unwrap()));
    p.mode = "web_fetch".into();
    p.fallback = true;
    (p, listener)
}
fn wire(stream: bool, msg: Value) -> (&'static str, String) {
    if !stream {
        return ("application/json", msg.to_string());
    }
    let mut events = vec![json!({"type":"message_start","message":{"content":[]}})];
    for (index, b) in msg["content"].as_array().unwrap().iter().enumerate() {
        let mut block = b.clone();
        let delta = match block["type"].as_str() {
            Some("text") => {
                block["text"] = json!("");
                Some(json!({"type":"text_delta","text":b["text"]}))
            }
            Some("tool_use") => {
                block["input"] = json!({});
                Some(json!({"type":"input_json_delta","partial_json":b["input"].to_string()}))
            }
            _ => None,
        };
        events.push(json!({"type":"content_block_start","index":index,"content_block":block}));
        if let Some(delta) = delta {
            events.push(json!({"type":"content_block_delta","index":index,"delta":delta}));
        }
        events.push(json!({"type":"content_block_stop","index":index}));
    }
    events.push(json!({"type":"message_delta","delta":{"stop_reason":msg["stop_reason"]}}));
    events.push(json!({"type":"message_stop"}));
    (
        "text/event-stream; charset=utf-8",
        events
            .into_iter()
            .map(|e| format!("data: {e}\n\n"))
            .collect(),
    )
}

#[tokio::test]
async fn smart_prefers_one_text_request_and_never_attaches_the_url() {
    let (mut p, handle) = gateway(200, done("本机正文总结。"));
    p.mode = "smart".into();
    let r = summarize_page(&p, KEY, ARTICLE, || Ok(()), async { local_copy() })
        .await
        .unwrap();
    assert_eq!(r.source, "local");
    let req = handle.join().unwrap().1;
    assert!(req.to_string().contains("测试正文") && req.get("tools").is_none());
    assert!(!req.to_string().contains(ARTICLE));
}

#[tokio::test]
async fn smart_tries_the_reader_before_a_labelled_intro() {
    for success in [false, true] {
        let (mut p, socket) = relay();
        p.mode = "smart".into();
        let handle = thread::spawn(move || {
            if success {
                respond(
                    &socket,
                    200,
                    json!({"stop_reason":"end_turn","content":[fetched(ARTICLE),{"type":"text","text":"读取成功。"}]}),
                );
            } else {
                respond(&socket, 422, json!({"error":"unsupported web_fetch"}));
                let second = respond(&socket, 200, done("网站介绍。")).1;
                assert!(
                    second.to_string().contains("网站标题和简介")
                        && second.to_string().contains("设计工具")
                );
                assert!(second.get("tools").is_none() && !second.to_string().contains(ARTICLE));
            }
        });
        let r = summarize_page(&p, KEY, ARTICLE, || Ok(()), async { only_intro() })
            .await
            .unwrap();
        assert_eq!(r.source, if success { "server" } else { "intro" });
        handle.join().unwrap();
    }
}

// Both wire shapes seen on a Messages-compatible relay, including preamble text.
// The answer must come from the matching tool_result round trip only.
#[tokio::test]
async fn client_reader_uses_exact_target_and_id_on_json_and_sse() {
    for stream in [false, true] {
        for smart in [false, true] {
            let (mut p, socket) = relay();
            p.stream = stream;
            if smart {
                p.mode = "smart".into();
            }
            let handle = thread::spawn(move || {
                let mut reply = request_tool(tool("web_fetch", json!({"url":ARTICLE})));
                if stream {
                    reply["content"]
                        .as_array_mut()
                        .unwrap()
                        .insert(0, json!({"type":"text","text":"正在读取"}));
                }
                let first = respond_with(&socket, 200, |_| wire(stream, reply)).1;
                let second = respond_with(&socket, 200, |_| wire(stream, done("设计资源导航。"))).1;
                assert_eq!(first["stream"], stream);
                assert_eq!(second["stream"], stream);
                assert_eq!(first["messages"][0], second["messages"][0]);
                let result = &second["messages"][2]["content"][0];
                assert_eq!(result["type"], "tool_result");
                assert_eq!(result["tool_use_id"], "tc1");
                assert!(result["content"].as_str().unwrap().contains(if smart {
                    "网站标题和简介"
                } else {
                    "测试正文"
                }));
                assert!(!second.to_string().contains(KEY));
            });
            let r = summarize_page(&p, KEY, ARTICLE, || Ok(()), async {
                if smart { only_intro() } else { local_copy() }
            })
            .await
            .unwrap();
            assert_eq!(r.text, "设计资源导航。");
            assert_eq!(r.source, if smart { "intro" } else { "client" });
            handle.join().unwrap();
        }
    }
}

#[tokio::test]
async fn arbitrary_tools_and_retargeting_never_trigger_a_local_read() {
    let call = tool("web_fetch", json!({"url":ARTICLE}));
    for reply in [
        request_tool(tool("another_tool", json!({"url":ARTICLE}))),
        request_tool(tool("web_fetch", json!({"url":"https://other.example/"}))),
        request_tool(tool("web_fetch", json!({"url":ARTICLE,"extra":true}))),
        json!({"stop_reason":"tool_use","content":[call,call]}),
        json!({"stop_reason":"tool_use","content":[{"type":"tool_use","name":"web_fetch","input":{"url":ARTICLE}}]}),
        json!({"stop_reason":"end_turn","content":[call,{"type":"text","text":"partial"}]}),
    ] {
        let (mut p, handle) = gateway(200, reply);
        p.mode = "web_fetch".into();
        p.fallback = true;
        let err = summarize_page(&p, KEY, ARTICLE, || Ok(()), async {
            panic!("must not read")
        })
        .await
        .unwrap_err();
        assert!(matches!(err, Failure::Other(_)));
        handle.join().unwrap();
    }
}

#[tokio::test]
async fn requires_permission_and_never_loops_or_retries_authentication() {
    let reply = request_tool(tool("web_fetch", json!({"url":ARTICLE})));
    let (mut p, h) = gateway(200, reply.clone());
    p.mode = "web_fetch".into();
    let e = summarize_page(&p, KEY, ARTICLE, || Ok(()), async {
        panic!("no permission")
    })
    .await
    .unwrap_err();
    assert!(matches!(e, Failure::Reader(_)));
    h.join().unwrap();
    let (p, socket) = relay();
    let h = thread::spawn(move || {
        respond(&socket, 200, reply.clone());
        respond(&socket, 200, reply);
    });
    let e = summarize_page(&p, KEY, ARTICLE, || Ok(()), async { local_copy() })
        .await
        .unwrap_err();
    assert!(String::from(e).contains("工具调用未完成"));
    h.join().unwrap();
    let (mut p, h) = gateway(401, json!({}));
    p.mode = "smart".into();
    let e = summarize_page(&p, KEY, ARTICLE, || Ok(()), async { only_intro() })
        .await
        .unwrap_err();
    assert!(matches!(e, Failure::Stop(_)));
    h.join().unwrap();
}

#[tokio::test]
async fn capability_probes_verify_returned_nonce_and_actual_transport() {
    for stream in [false, true] {
        let (mut p, socket) = relay();
        p.stream = stream;
        let h = thread::spawn(move || {
            let basic = respond_with(&socket, 200, |_| wire(stream, done("OK"))).1;
            let web = respond_with(&socket, 200, |_| {
                wire(
                    stream,
                    request_tool(tool("web_fetch", json!({"url":"https://example.com/"}))),
                )
            })
            .1;
            let ask = respond_with(&socket, 200, |_| {
                wire(stream, request_tool(tool("read_bookmark", json!({}))))
            })
            .1;
            let result = respond_with(&socket, 200, |q| {
                let proof = q["messages"][2]["content"][0]["content"].as_str().unwrap();
                wire(stream, done(proof))
            })
            .1;
            for req in [basic, web, ask, result] {
                assert_eq!(req["stream"], stream);
                assert!(
                    !req.to_string().contains("突出主要用途") && !req.to_string().contains(ARTICLE)
                );
            }
        });
        for probe in [Probe::Basic, Probe::Web, Probe::Client] {
            let report = probe::run(&p, KEY, probe).await.unwrap();
            assert!(report.passed, "{report:?}");
        }
        h.join().unwrap();
    }
    let (mut p, h) = gateway(200, done("OK"));
    p.stream = true;
    let report = probe::run(&p, KEY, Probe::Basic).await.unwrap();
    assert!(!report.passed && report.detail.contains("实际返回了非流式"));
    h.join().unwrap();
    let (p, h) = gateway(429, json!({"error":"too many"}));
    assert!(probe::run(&p, KEY, Probe::Basic).await.is_err());
    h.join().unwrap();
}

#[tokio::test]
async fn organization_only_sends_display_metadata_or_caption_over_json_and_sse() {
    for stream in [false, true] {
        for video in [false, true] {
            let (mut provider, socket) = relay();
            provider.stream = stream;
            let handle = thread::spawn(move || {
                respond_with(&socket, 200, |_| {
                    wire(
                        stream,
                        done(
                            r#"{"title":"整理收藏","category":"实用工具","tags":["开源","开源","仓鼠"]}"#,
                        ),
                    )
                })
            });
            let mut meta =
                hamster_extract::identify("https://example.org/private?token=do-not-forward")
                    .unwrap();
            meta.image = Some("https://image.test/secret".into());
            meta.title = "资料标题".into();
            meta.description = "公开介绍文本".into();
            if video {
                meta.video = Some(hamster_extract::VideoInfo {
                    caption: Some("视频演示文案".into()),
                    author: Some("作者名字".into()),
                    from_share: true,
                });
            }
            let result = organize::suggest(&provider, KEY, &meta).await.unwrap();
            let body = handle.join().unwrap().1;
            assert_eq!(body["stream"], stream);
            assert_eq!(result.tags, ["开源", "仓鼠"]);
            assert_eq!(result.title, "整理收藏");
            assert!(body.get("tools").is_none());
            let text = body.to_string();
            for value in [KEY, "do-not-forward", "image.test", "作者名字"] {
                assert!(!text.contains(value));
            }
            assert_eq!(text.contains("资料标题"), !video);
            assert_eq!(text.contains("公开介绍文本"), !video);
            assert_eq!(text.contains("视频演示文案"), video);
        }
    }
}
