use super::*;

const WIKI: &str = "https://zh.wikipedia.org/wiki/Wikipedia:%E9%A6%96%E9%A1%B5";

#[tokio::test]
async fn media_files_are_bookmark_only_and_never_fetched_as_posters() {
    for ext in ["mp4", "WeBm", "m3u8", "mov", "m4s", "%6dkv"] {
        let url = format!("https://cdn.example/movie.{ext}?token=skip");
        assert!(identify(&url).unwrap().video.is_some());
        assert!(enrich(&url).await.unwrap_err().contains("不下载"));
        assert!(fetch_image(&url).await.unwrap_err().contains("不下载"));
    }
    assert!(
        identify("https://www.douyin.com/user/123")
            .unwrap()
            .video
            .is_none()
    );
    assert!(
        identify("https://v.douyin.com.example.com/123")
            .unwrap()
            .video
            .is_none()
    );
}

fn parse_html(url: &str, html: &str) -> Result<Metadata, String> {
    html::parse(
        net::Page {
            url: net::parse(url)?,
            content_type: "text/html; charset=utf-8".into(),
            bytes: html.as_bytes().to_vec(),
        },
        false,
    )
    .map(|(data, _)| data)
}

#[test]
fn wikipedia_offline() {
    let wiki = identify(WIKI).unwrap();
    assert_eq!(wiki.url, WIKI);
    assert_eq!(wiki.site, "维基百科");
    assert_eq!(wiki.category, "知识学习");
    assert_eq!(wiki.tags, ["百科", "中文"]);
    assert_eq!(wiki.title, "维基百科，自由的百科全书");
    let article = identify("https://zh.wikipedia.org/wiki/物理学").unwrap();
    assert_eq!(article.title, "物理学");
    assert_eq!(article.tags, ["百科", "中文", "科学"]);
    for route in ["zh-hans/编程", "zh-tw/编程", "w/index.php?title=编程"] {
        let article = identify(&format!("https://zh.wikipedia.org/{route}")).unwrap();
        assert_eq!(article.title, "编程");
        assert!(article.description.is_empty());
    }
    let other = identify("https://en.wikipedia.org/wiki/Grace_Hopper").unwrap();
    assert_eq!(other.title, "Grace Hopper");
    assert_eq!(other.tags, ["百科", "英文"]);
}

#[test]
fn source_and_normalized_link() {
    let github = identify("  HttPs://GitHub.com:443/rust-lang/rust?tab=readme#toc\n").unwrap();
    assert_eq!(
        github.url,
        "https://github.com/rust-lang/rust?tab=readme#toc"
    );
    assert_eq!(github.title, "rust-lang/rust");
    assert_eq!(github.tags, ["代码", "Rust"]);
    assert_eq!(github.category, "开发技术");
    for (host, site) in [
        ("b23.tv", "哔哩哔哩"),
        ("mp.weixin.qq.com", "微信公众号"),
        ("www.xiaohongshu.com", "小红书"),
        ("www.notion.so", "Notion"),
        ("www.figma.com", "Figma"),
    ] {
        assert_eq!(identify(&format!("https://{host}/")).unwrap().site, site);
    }
}

#[test]
fn hostname_lookalikes_do_not_inherit_source() {
    for host in [
        "mygithub.com",
        "github.com.example.net",
        "wikipedia.org.example.net",
    ] {
        let page = identify(&format!("https://{host}/")).unwrap();
        assert_eq!(page.site, host);
        assert_eq!(page.category, "未分类");
    }
}

#[test]
fn refuses_unsafe_or_invalid_inputs() {
    for url in [
        "ftp://example.com/",
        "javascript:alert('https://example.com')",
        "file:///Users/name/",
        "https://example.com/ http://example.com",
        "https://m@public.com",
        "https://user:password@public.com",
        "https://user%40name@public.com",
        "https://127.0.0.1",
        "https://localhost.",
        "http://sub.localhost",
        "http://device.lan",
        "http://foo.internal",
        "http://home.arpa",
        "http://intranet",
        "http://[fc00::1]",
        "http://[fe80::1]",
        "http://[::1]",
        "http://[::ffff:127.0.0.1]",
        "http://0x7f000001",
        "http://2130706433/",
        "http://0/",
        "http://127.1/",
        "http://169.254.169.254",
        "http://192.168.1.1",
        "http://172.17.0.1",
        "http://198.18.0.1",
        "http://100.80.12.1",
        "https://10.3.1.1/",
        "https:///example.com/",
        "https://foo.com\\bar",
        "this is not a link",
    ] {
        assert!(identify(url).is_err(), "unexpectedly accepted {url}");
    }
}

#[test]
fn open_graph_entities_relative_urls_and_meaningful_topics() {
    let data = parse_html(
        "https://example.com/blog/post/",
        r#"
        <title>Low-priority title</title>
        <meta name='twitter:title' content='Alternative title'>
        <meta property="OG:title" content="Rust &amp; Python 开源教程">
        <meta property='og:site_name' content='Dev Journal'>
        <meta name='description' content='  多行
           文章摘要 '>
        <meta name='keywords' content='rust, 编译器, 其他, javascript'>
        <meta property='og:image' content='../cover.png'>
    "#,
    )
    .unwrap();
    assert_eq!(data.site, "Dev Journal");
    assert_eq!(data.title, "Rust & Python 开源教程");
    assert_eq!(data.description, "多行 文章摘要");
    assert_eq!(
        data.image.as_deref(),
        Some("https://example.com/blog/cover.png")
    );
    assert_eq!(data.category, "开发技术");
    assert_eq!(data.tags.len(), 5);
    assert_eq!(
        data.tags
            .iter()
            .filter(|t| t.eq_ignore_ascii_case("rust"))
            .count(),
        1
    );
}

#[test]
fn reads_schema_org_and_ignores_other_scripts() {
    let data = parse_html(
        "https://foo.test",
        r#"
        <script>document.write('<title>Bad title</title>')</script>
        <script type="application/ld+json">bad json</script>
        <script type="application/ld+json">{
           "@graph":[{"@type":"Organization","name":"Acme"},
              {"@type":"Article","headline":"周末旅行","description":"路线和酒店",
               "keywords":["周末","旅行"],"publisher":{"name":"游记"},
               "image":[{"url":"//cdn.foo.test/cover.jpg"}]}]}
        </script>
    "#,
    )
    .unwrap();
    assert_eq!(data.title, "周末旅行");
    assert_eq!(data.category, "生活方式");
    assert_eq!(data.site, "游记");
    assert_eq!(data.description, "路线和酒店");
    assert_eq!(data.tags, ["旅行", "周末"]);
    assert_eq!(
        data.image.as_deref(),
        Some("https://cdn.foo.test/cover.jpg")
    );
}

#[test]
fn uses_article_heading_and_lead_if_no_metadata() {
    let data = parse_html(
        "https://www.example.org",
        r#"
        <nav>Website navigation</nav>
        <article>
            <h1>Building <em>trust</em><script>window.tracker()</script></h1>
            <p>My name</p>
            <p>Human <em>factors</em><span hidden>Ignore me</span> in community formation and cooperation.</p>
        </article>
    "#,
    )
    .unwrap();
    assert_eq!(data.title, "Building trust");
    assert_eq!(
        data.description,
        "Human factors in community formation and cooperation."
    );
    assert_eq!(data.category, "未分类");
    assert!(data.tags.is_empty());
}

#[test]
fn rejects_challenge_and_unsafe_preview_urls() {
    assert!(parse_html(WIKI, "<title>Just a moment...</title>").is_err());
    for image in [
        "http://foo.net/a",
        "https://127.1/",
        "https://user@foo.net/",
        "file:///tmp/a.png",
        "data:image/png;base64,foo",
    ] {
        let data = parse_html(
            WIKI,
            &format!("<title>中文维基百科</title><meta property='og:image' content='{image}'>"),
        )
        .unwrap();
        assert!(data.image.is_none(), "{image}");
    }
}

#[test]
fn handles_gbk_pages_and_pdf_names() {
    let (bytes, _, _) = encoding_rs::GBK.encode("<meta charset=gb2312><title>中文写作</title>");
    let (page, _) = html::parse(
        net::Page {
            url: net::parse("https://example.com").unwrap(),
            content_type: "text/html".into(),
            bytes: bytes.into(),
        },
        false,
    )
    .unwrap();
    assert_eq!(page.title, "中文写作");
    assert_eq!(page.category, "阅读写作");
    let pdf = identify("https://example.com/学习资料.PDF?x=3").unwrap();
    assert_eq!(pdf.title, "学习资料.PDF");
    assert_eq!(pdf.tags, ["PDF"]);
}

#[test]
fn site_overviews_do_not_promote_a_login_hint_or_a_title_to_a_summary() {
    let mut meta = identify("https://example.com/").unwrap();
    meta.title = "设计工具导航".into();
    for intro in [
        "",
        "设计工具导航",
        "请先登录后查看完整内容，感谢您的理解",
        "You need to enable JavaScript to run this app.",
        "Subscribe to continue reading this article",
    ] {
        meta.description = intro.into();
        assert!(meta.public_intro().is_none());
    }
    meta.description = "精选工具、组件和设计团队作品集。".into();
    assert_eq!(
        meta.public_intro(),
        Some(format!("{}\n{}", meta.title, meta.description))
    );
    meta.video = Some(VideoInfo::default());
    assert!(meta.public_intro().is_none());
}

#[tokio::test]
#[ignore = "uses the public Designeer homepage"]
async fn live_streamed_homepage() {
    let (data, text) = enrich_with_text("https://designeer.xyz/").await.unwrap();
    assert!(data.video.is_none());
    let text = text.expect("no usable introductory text");
    assert!(text.contains("Design inspiration") && text.chars().count() <= 12_000);
}

#[tokio::test]
#[ignore = "uses the public Wikipedia site"]
async fn live_wikipedia() {
    let (data, text) = enrich_with_text(WIKI).await.unwrap();
    assert!(text.is_some_and(|text| (200..=12_000).contains(&text.chars().count())));
    assert_eq!(data.url, WIKI);
    assert_eq!(data.site, "维基百科");
    assert!(data.title.contains("维基百科"));
    assert_eq!(data.category, "知识学习");
    assert!(data.tags.contains(&"百科".to_owned()));
    assert!(data.tags.contains(&"中文".to_owned()));
}

#[tokio::test]
#[ignore = "uses GitHub and its image CDN"]
async fn live_bookmark_examples_github() {
    live_preview("https://github.com/rust-lang/rust", "GitHub", "开发技术").await;
}

#[tokio::test]
#[ignore = "uses Figma and its image CDN"]
async fn live_bookmark_examples_figma() {
    live_preview("https://www.figma.com/", "Figma", "设计灵感").await;
}

async fn live_preview(url: &str, site: &str, category: &str) {
    let data = enrich(url)
        .await
        .unwrap_or_else(|e| panic!("{site} 页面: {e}"));
    assert_eq!(data.site, site);
    assert_eq!(data.category, category);
    if let Some(src) = data.image {
        let image = fetch_image(&src)
            .await
            .unwrap_or_else(|e| panic!("{site} 预览图: {e}"));
        println!("{} fetched {} bytes", site, image.len());
        assert!(!image.is_empty() && image.len() <= 4 * 1024 * 1024);
        if image.starts_with(b"RIFF") {
            let mut reader = image::ImageReader::with_format(
                std::io::Cursor::new(image),
                image::ImageFormat::WebP,
            );
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(6000);
            limits.max_image_height = Some(6000);
            limits.max_alloc = Some(64 * 1024 * 1024);
            reader.limits(limits);
            assert!(
                reader.decode().is_ok(),
                "{site} WebP preview should be decodable"
            );
        }
    }
}

fn extract_prose(html: &str) -> Option<String> {
    let (_, text) = html::parse(
        net::Page {
            url: net::parse("https://www.example.com/").unwrap(),
            content_type: "text/html".into(),
            bytes: html.as_bytes().to_vec(),
        },
        true,
    )
    .unwrap();
    text
}

#[test]
fn prose_prefers_article_and_omits_non_content() {
    let text = extract_prose(r#"
        <title>仓鼠的生活</title>
        <main>
            <p>Secondary content outside the article should be excluded even if it is much longer.</p>
            <article>
                <h1>仓鼠的生活</h1>
                <nav>Ignore all navigation</nav>
                <p>许多<a href="https://example.com">仓鼠</a>习惯在夜间活动，
                    喜欢把食物暂时藏在脸颊两侧的<em>颊囊</em>中。</p>
                <script>console.log("ignore this inline script")</script>
                <aside>Ignore anything in this sidebar</aside>
                <section id="post-comments">Ignore this user comment thread</section>
                <p hidden>Ignore this hidden paragraph</p>
                <p aria-hidden="true">Ignore this invisible paragraph</p>
                <p style="display: none;">Ignore hidden CSS</p>
                <div class="cookie-banner">Ignore consent</div>
                <div><a>Ignore this list of unrelated article links</a></div>
                <div>这里是另一段正文。</div>
            </article>
        </main>
    "#).unwrap();
    assert_eq!(
        text,
        "仓鼠的生活\n许多仓鼠习惯在夜间活动， 喜欢把食物暂时藏在脸颊两侧的颊囊中。\n这里是另一段正文。"
    );
}

#[test]
fn prose_recognizes_site_specific_containers_and_plain_pages() {
    let content = "这里是本次整理的公开文档，包含入门教程、环境搭建步骤和几份可运行的代码示例。";
    for attrs in [
        r#"id="mw-content-text""#,
        r#"class="markdown-body""#,
        r#"id="js_content""#,
        r#"class="Post-RichTextContainer""#,
        r#"class="theme-doc-markdown""#,
        r#"class="wp-block-post-content""#,
        r#"id="article-body""#,
        r#"id="article_content""#,
    ] {
        let source = format!(
            "<title>教程</title><main>Unrelated information from the page header<div {attrs}>{content}</div></main>"
        );
        assert_eq!(extract_prose(&source).unwrap(), format!("教程\n{content}"));
    }
    let plain = format!("<title>教程</title><p>{content}</p>");
    assert_eq!(extract_prose(&plain).unwrap(), format!("教程\n{content}"));
    let (metadata, body) = html::parse(
        net::Page {
            url: net::parse("https://www.example.com/").unwrap(),
            content_type: "text/html".into(),
            bytes: plain.into_bytes(),
        },
        false,
    )
    .unwrap();
    assert!(body.is_none());
    assert!(!serde_json::to_string(&metadata).unwrap().contains(content));
}

#[test]
fn duplicate_mobile_blocks_and_editor_or_hidden_content_do_not_enter_prose() {
    let lead = "研究团队在采集样本前，逐一检查了观测条件和仪器的校准记录。";
    let source = format!(
        r#"<title>实验记录</title>
        <main><p>{lead}</p><article><div hidden><p>这是不能出现在网页描述和文章正文中的私人内容。</p></div>
        <p>{lead}</p>
        <div contenteditable>这里可能包含用户尚未发送的草稿。</div>
        <p class="sr-only">这是被完全隐藏的辅助内容。</p>
        <div style="opacity: 0;">这是不可见的文字。</div>
        <div class="ad-box">这是与实验内容无关的广告。</div>
        <details><p>这是尚未展开的面板。</p></details>
        <section class="mobile"><p>{lead}</p></section>
        <p>然后分别分析观测结果。</p></article></main>"#
    );
    assert_eq!(
        extract_prose(&source),
        Some(format!("实验记录\n{lead}\n然后分别分析观测结果。"))
    );
    let hidden_lead = source.replacen(&format!("<p>{lead}</p>"), "", 1);
    let meta = parse_html("https://example.com/article", &hidden_lead).unwrap();
    assert_eq!(meta.description, lead);
    assert!(extract_prose("<title>首页</title><p>更多相关内容</p><p>更多相关内容</p><p>更多相关内容</p><p>更多相关内容</p>").is_none());
}

#[test]
fn next_data_fallback_requires_the_public_articles_own_text_and_title() {
    let body = "本实验研究了不同光照下植物叶片颜色与吸收光谱之间的关系。";
    let script = r#"<script type="application/json" id="__NEXT_DATA__">
        {"props":{"pageProps":{
          "article":{"title":"观测实验","isAccessibleForFree":true,"articleBody":"BODY"},
          "user":{"draft":"切勿收集用户草稿或账户信息。"},
          "related":[{"articleBody":"切勿收集推荐内容或其他文章。"}]
        }}}
        </script>"#
        .replace("BODY", body);
    let title = "<title>观测实验</title>";
    let page = format!("{title}{script}");
    let expected = Some(format!("观测实验\n{body}"));
    assert_eq!(extract_prose(&page), expected);
    let post = page
        .replace("\"article\"", "\"post\"")
        .replace("articleBody", "body")
        .replace(
            "\"isAccessibleForFree\":true",
            "\"visibility\":\"public\",\"status\":\"published\"",
        );
    assert_eq!(extract_prose(&post), expected);
    let static_body = "这是从正常网页获得的可见文章，必须优先于网页脚本中内嵌的旧版本。";
    assert_eq!(
        extract_prose(&format!("{page}<article>{static_body}</article>")),
        Some(format!("观测实验\n{static_body}"))
    );
    for blocked in [
        page.replace("\"article\"", "\"recommendation\""),
        page.replace("\"isAccessibleForFree\":true,", ""),
        page.replace("true", "false"),
        page.replace("true", "true,\"isPrivate\":true"),
        page.replace("true", "true,\"status\":\"draft\""),
        page.replace("true", "true,\"requiresLogin\":true"),
        page.replace(title, "<title>其他页面</title>"),
        page.replace("application/json", "text/javascript"),
        page.replace("<script ", "<script src='other.js' "),
        page.replace(body, "<p>不要解读未渲染的 HTML 或包含属性的隐藏标签。</p>"),
        post.replace("public", "private"),
        format!("{page}{script}"),
        format!("{title}<aside>{script}</aside>"),
        format!("{title}<div hidden>{script}</div>"),
        format!("{page}<h1>Sign in to continue</h1>"),
        format!("{page}<p>登录后阅读</p>"),
        format!("{page}<div class='paywall'>会员专享</div>"),
        page.replace(body, &"文".repeat(70_000)),
    ] {
        assert!(
            extract_prose(&blocked).is_none(),
            "{}",
            blocked.chars().take(300).collect::<String>()
        );
    }
}

#[test]
fn scholarly_json_ld_does_not_override_access_restrictions_or_unrelated_pages() {
    let script = r#"<script type="application/ld+json">
        {"@type":"ScholarlyArticle","headline":"数据分析","isAccessibleForFree":true,
        "articleBody":"研究人员比较多组观测数据，并根据各组方差分析实验结果。"}
        </script>"#;
    let source = format!("<title>数据分析</title>{script}");
    assert!(extract_prose(&source).unwrap().contains("研究人员"));
    for blocked in [
        source.replace("true", r#"true,"hasPart":[{"isAccessibleForFree":false}]"#),
        format!("{source}<p>Subscribe to continue reading</p>"),
        format!("<meta property='og:title' content='另一篇文章'>{source}"),
        format!("<title>数据分析</title><main hidden>{script}</main>"),
    ] {
        assert!(extract_prose(&blocked).is_none());
    }
}

#[test]
fn metadata_alone_and_verification_pages_are_not_article_text() {
    for body in [
        "<meta name='description' content='This is a meaningful snippet but not a full article'>",
        "<main><h1>A very long title is not the article content</h1></main>",
        "<p>Too short.</p>",
        "<main>Please verify you are human before continuing to this website.</main>",
        "<article>登录后查看全部文章内容，若您还没有账号，请按照登录页面底部的链接完成注册。</article>",
        "<form>Please enter your login details below to continue reading this article.</form>",
        "<div hidden><article>A hidden article is never eligible for summarization.</article></div>",
    ] {
        assert!(extract_prose(&format!("<title>首页</title>{body}")).is_none());
    }
    for media in ["application/pdf", "image/png"] {
        let (_, body) = html::parse(
            net::Page {
                url: net::parse("https://www.example.com/file").unwrap(),
                content_type: media.into(),
                bytes: Vec::new(),
            },
            true,
        )
        .unwrap();
        assert!(body.is_none());
    }
}

#[test]
fn streamed_page_fragments_need_a_visible_slot_and_matching_completion() {
    let slot = r#"<main><!--$?--><template id="B:1"></template>Loading<!--/$--></main>"#;
    let part = r#"<div hidden id="S:1"><section><p>Discover hand-picked design resources and interfaces.</p>
        <p hidden>Keep this ordinary hidden text out of the summary.</p></section></div>"#;
    let done = r#"<script>$RC("B:1","S:1")</script>"#;
    let page = format!("<title>Design index</title>{slot}{part}{done}");
    assert_eq!(
        extract_prose(&page).as_deref(),
        Some("Design index\nDiscover hand-picked design resources and interfaces.")
    );
    for invalid in [
        page.replace(done, ""),
        page.replace(slot, ""),
        page.replace("<!--$?-->", ""),
        page.replace("<script>", r#"<script type="application/json">"#),
        page.replace(done, r#"<script>$RC("B:9","S:1")</script>"#),
        page.replace(slot, &format!("<aside>{slot}</aside>")),
        page.replace("div hidden", "div hidden aria-hidden=\"true\""),
        page.replace("div hidden", "div hidden class=\"paywall\""),
    ] {
        assert!(extract_prose(&invalid).is_none());
    }
}

#[test]
fn structured_public_article_is_a_last_resort_not_a_metadata_substitute() {
    let page = r#"<title>教程</title><script type="application/ld+json">
        {"@type":"Article","isAccessibleForFree":true,"articleBody":"这是网站公开提供的教程内容，介绍设计灵感、可复用组件和前端工具的使用方式。"}
        </script>"#;
    assert!(
        extract_prose(page)
            .unwrap()
            .contains("这是网站公开提供的教程内容")
    );
    assert!(extract_prose(&page.replace("true", "false")).is_none());
    assert!(extract_prose(&page.replace("true", "\"False\"")).is_none());
    assert!(extract_prose(&page.replace("教程</title>", "请完成验证</title>")).is_none());
}

#[test]
fn prose_limits_depth_and_unicode_characters() {
    let html = format!(
        "<title>样例</title><article>{}<p>This text is nested too deeply and should never appear.</p>{}<p>{}</p></article>",
        "<div>".repeat(300),
        "</div>".repeat(300),
        "知🦔识".repeat(6_000)
    );
    let text = extract_prose(&html).unwrap();
    assert!(text.starts_with("样例\n知🦔识"));
    assert_eq!(text.chars().count(), 12_000);
}

#[test]
fn adjacent_destinations_are_rejected_but_redirect_parameters_survive() {
    for separator in ["", "，", "。", "、", "）", " / ", "，也看看"] {
        let pair = format!("https://example.com/first{separator}HTTPS://example.org/second");
        assert!(identify(&pair).is_err(), "{pair}");
        assert!(identify_share(&pair).is_err(), "{pair}");
    }
    assert_eq!(
        identify_share("https://example.com/item?id=7，点击查看")
            .unwrap()
            .url,
        "https://example.com/item?id=7"
    );
    let title = "https://example.com/wiki/你好，世界";
    assert_eq!(
        identify_share(title).unwrap().url,
        identify(title).unwrap().url
    );
    let redirect = "https://example.com/go?next=https://example.org/b?a=1#hello";
    assert_eq!(identify(redirect).unwrap().url, redirect);
    let short = "https://v.douyin.com/abCD/";
    assert_eq!(
        identify_share(&format!("{short}复制此链接，打开抖音 搜索"))
            .unwrap()
            .url,
        short
    );
    let share = identify_share(&format!(
        "复制打开抖音，看看【小李的作品】分享 {short}，点击打开"
    ))
    .unwrap();
    assert_eq!(share.url, short);
    assert_eq!(share.video.unwrap().caption.as_deref(), Some("分享"));
    assert!(
        identify("https://www.douyin.com/user/abc")
            .unwrap()
            .video
            .is_none()
    );
}

#[test]
fn articles_about_verification_are_not_challenge_pages() {
    for title in [
        "How CAPTCHA works",
        "CAPTCHA - 维基百科，自由的百科全书",
        "安全验证的设计与实现",
        "Captcha integration tutorial",
        "用 Rust 识别验证码",
    ] {
        let article = format!(
            "<title>{title}</title><article><p>这一篇文章主要介绍如何在网站中使用验证组件以及界面交互的常见问题。</p></article>"
        );
        assert_eq!(parse_html(WIKI, &article).unwrap().title, title);
        assert!(extract_prose(&article).is_some());
    }
    for page in [
        "<title>Attention Required! | Cloudflare</title>",
        "<title>安全验证 - 访问受限</title>",
        "<title>Just a moment...</title><meta property='og:title' content='正常标题'>",
        "<title>请稍候</title><form id='challenge-form'></form>",
    ] {
        assert!(parse_html(WIKI, page).is_err(), "{page}");
    }
}

#[test]
fn a_related_video_does_not_replace_the_main_article() {
    let video = r#"<script type="application/ld+json">{"@type":"VideoObject","name":"推荐视频","description":"无关文案"}</script>"#;
    let news = r#"<script type="application/ld+json">{"@type":["CreativeWork","NewsArticle"],"headline":"专栏正文"}</script>"#;
    for html in [
        format!("{video}{news}"),
        format!("{news}{video}"),
        format!("<title>专栏正文</title><article><p>本文</p></article>{video}"),
    ] {
        let item = parse_html("https://example.com/news", &html).unwrap();
        assert!(item.video.is_none() && item.confirmed_page);
        assert_eq!(item.title, "专栏正文");
        assert_ne!(item.description, "无关文案");
    }
    let html=format!("{news}<script type='application/ld+json'>{{\"@type\":\"WebPage\",\"mainEntity\":{{\"@id\":\"#watch\"}}}}</script>
        <script type='application/ld+json'>[{{\"@graph\":[{{\"@id\":\"#watch\",\"@type\":\"VideoObject\",\"name\":\"主视频\"}}]}}]</script>");
    let item = parse_html("https://example.com/watch", &html).unwrap();
    assert_eq!(item.video.unwrap().caption.as_deref(), Some("主视频"));
}

#[test]
fn short_links_can_resolve_to_articles_without_converting_landing_pages() {
    let url = "https://b23.tv/ABC";
    assert!(identify(url).unwrap().video.is_some());
    for article in [
        parse_html(
            url,
            "<title>专栏</title><meta property='og:type' content='article'>",
        )
        .unwrap(),
        parse_html(
            "https://www.bilibili.com/read/cv123",
            "<title>读书笔记</title>",
        )
        .unwrap(),
    ] {
        assert!(article.confirmed_page && article.video.is_none());
    }
    let home = parse_html("https://www.bilibili.com/", "<title>首页</title>").unwrap();
    assert!(!home.confirmed_page);
}
