//! Clipboard hints are local and transient. Only the confirmation command saves a URL.
use hamster_extract::Metadata;
use tauri::AppHandle;

#[cfg(any(target_os = "macos", windows, test))]
const LIMIT: usize = 8192;
#[cfg(any(target_os = "macos", windows))]
const LIFETIME: std::time::Duration = std::time::Duration::from_secs(16);

// CF_UNICODETEXT is NUL-terminated and may have trailing allocation padding.
// Kept independent of Win32 so the format can be tested on every build host.
#[cfg(any(windows, test))]
fn decode_windows_text(units: &[u16]) -> Option<String> {
    let n = units.iter().take(LIMIT + 1).position(|&c| c == 0)?;
    if n == 0 {
        return None;
    }
    String::from_utf16(&units[..n]).ok()
}

#[test]
fn windows_text_is_bounded_and_terminated() {
    let data: Vec<u16> = "中文分享 🐹\0padding".encode_utf16().collect();
    assert_eq!(decode_windows_text(&data).as_deref(), Some("中文分享 🐹"));
    assert_eq!(decode_windows_text(&[0xd800, 0]), None);
    assert_eq!(decode_windows_text(&[65, 66]), None);
    assert_eq!(decode_windows_text(&[0]), None);
    let mut boundary = vec![65; LIMIT];
    boundary.push(0);
    assert_eq!(decode_windows_text(&boundary).unwrap().len(), LIMIT);
    boundary.insert(0, 65);
    assert_eq!(decode_windows_text(&boundary), None);
}

#[cfg(target_os = "macos")]
pub use mac::{copy, current, dismiss, set_enabled, start};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{copy, current, dismiss, set_enabled, start};

#[cfg(not(any(target_os = "macos", windows)))]
pub fn start(_: AppHandle, _: bool) {}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn set_enabled(_: &AppHandle, _: bool) {}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn dismiss(_: &AppHandle) {}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn current(_: &AppHandle) -> Option<Metadata> {
    None
}
#[cfg(not(any(target_os = "macos", windows)))]
pub fn copy(_: &AppHandle, _: &str) -> Result<(), String> {
    Err("当前平台暂不支持剪贴板操作".into())
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{AppHandle, LIFETIME, LIMIT, Metadata};
    use block2::RcBlock;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSEvent, NSPasteboard, NSScreen, NSWindow, NSWindowCollectionBehavior as Behavior,
    };
    use objc2_foundation::{NSError, NSPoint, NSSet, NSString, ns_string};
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };
    use tauri::{Emitter, Manager};

    const TEXT: &str = "public.utf8-plain-text";
    const LINK: &str = "public.url";

    #[derive(Default)]
    struct Monitor {
        // None means disabled. A new baseline never inspects the pre-existing item.
        observed: Option<isize>,
        // Invalidate pending asynchronous pattern checks, even across disable/re-enable.
        revision: u64,
        // Keep only parsed bookmark fields during the confirmation window.
        prompt: Option<(Metadata, Instant)>,
    }

    fn with_monitor<T>(app: &AppHandle, f: impl FnOnce(&mut Monitor) -> T) -> T {
        let state = app.state::<Mutex<Monitor>>();
        let mut monitor = state.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut monitor)
    }

    pub fn start(app: AppHandle, enabled: bool) {
        app.manage(Mutex::new(Monitor::default()));
        set_enabled(&app, enabled);
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                if !with_monitor(&app, |m| m.observed.is_some()) {
                    continue;
                }
                let handle = app.clone();
                // Keep at most one poll queued if the main loop is busy.
                let (done, completed) = tokio::sync::oneshot::channel();
                if app
                    .run_on_main_thread(move || {
                        poll(&handle);
                        let _ = done.send(());
                    })
                    .is_err()
                    || completed.await.is_err()
                {
                    break;
                }
            }
        });
    }

    pub fn set_enabled(app: &AppHandle, enabled: bool) {
        if enabled != with_monitor(app, |m| m.observed.is_some()) {
            let baseline = enabled.then(|| NSPasteboard::generalPasteboard().changeCount());
            with_monitor(app, |m| m.observed = baseline);
            dismiss(app);
        }
    }

    pub fn current(app: &AppHandle) -> Option<Metadata> {
        with_monitor(app, |m| {
            let (item, since) = m.prompt.as_ref()?;
            (since.elapsed() < LIFETIME
                && m.observed == Some(NSPasteboard::generalPasteboard().changeCount()))
            .then(|| item.clone())
        })
    }

    pub fn dismiss(app: &AppHandle) {
        let visible = with_monitor(app, |m| {
            m.revision += 1;
            m.prompt.take().is_some()
        });
        if visible && let Some(window) = app.get_webview_window("clip") {
            let _ = window.hide();
            let _ = app.emit_to("clip", "clip-change", "");
        }
    }

    pub fn copy(app: &AppHandle, text: &str) -> Result<(), String> {
        // Explicit user action. Consume our own change, without turning monitoring on.
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        let ok = board.setString_forType(&NSString::from_str(text), &NSString::from_str(TEXT));
        with_monitor(app, |m| {
            m.observed = m.observed.map(|_| board.changeCount())
        });
        dismiss(app);
        ok.then_some(()).ok_or_else(|| "未能写入剪贴板".to_string())
    }

    fn poll(app: &AppHandle) {
        let Some(last) = with_monitor(app, |m| m.observed) else {
            return;
        };
        let board = NSPasteboard::generalPasteboard();
        let count = board.changeCount();
        if count == last {
            if with_monitor(app, |m| {
                m.prompt
                    .as_ref()
                    .is_some_and(|(_, since)| since.elapsed() >= LIFETIME)
            }) {
                dismiss(app);
            }
            return;
        }
        dismiss(app);
        let revision = with_monitor(app, |m| {
            if m.observed != Some(last) {
                return None;
            }
            m.observed = Some(count);
            Some(m.revision)
        });
        let Some(revision) = revision else { return };
        let handle = app.clone();
        detect_candidate(&board, move |kind| {
            if let Some(kind) = kind {
                let app = handle.clone();
                let _ = handle.run_on_main_thread(move || read_link(&app, revision, count, kind));
            }
        });
    }

    fn detect_candidate(
        board: &NSPasteboard,
        done: impl Fn(Option<&'static str>) + Send + Sync + 'static,
    ) {
        let Some(kind) = board
            .types()
            .and_then(|types| allowed_type(types.iter().map(|s| s.to_string())))
        else {
            return done(None);
        };

        // On 15.4+, let macOS screen untyped text without disclosing it to this app.
        if kind == TEXT && objc2::available!(macos = 15.4) {
            // Ask for standalone URLs and links embedded in share text. Raw values avoid
            // loading AppKit symbols unavailable on older deployment targets.
            let patterns = NSSet::from_slice(&[
                ns_string!("com.apple.appkit.pasteboard-detection-pattern.probable-web-url"),
                ns_string!("com.apple.appkit.pasteboard-detection-pattern.dd.link"),
            ]);
            let check = RcBlock::new(move |matches: *mut NSSet<NSString>, error: *mut NSError| {
                // SAFETY: AppKit owns the nullable result for this callback's duration.
                let matched = unsafe { matches.as_ref() }.is_some_and(|set| set.count() > 0);
                done((error.is_null() && matched).then_some(kind));
            });
            board.detectPatternsForPatterns_completionHandler(&patterns, &check);
        } else {
            done(Some(kind));
        }
    }

    fn allowed_type(types: impl IntoIterator<Item = impl AsRef<str>>) -> Option<&'static str> {
        let mut kind = None;
        for name in types {
            match name.as_ref() {
                "org.nspasteboard.ConcealedType"
                | "org.nspasteboard.TransientType"
                | "org.nspasteboard.AutoGeneratedType"
                | "de.petermaurer.TransientPasteboardType"
                | "com.agilebits.onepassword"
                | "com.1password"
                | "public.file-url" => return None,
                LINK => kind = Some(LINK),
                TEXT if kind.is_none() => kind = Some(TEXT),
                _ => {}
            }
        }
        kind
    }

    fn read_candidate(board: &NSPasteboard, count: isize, kind: &str) -> Option<Metadata> {
        if board.changeCount() != count {
            return None;
        }
        let items = board.pasteboardItems()?;
        if items.count() != 1 || board.changeCount() != count {
            return None;
        }
        let item = items.objectAtIndex(0);
        let read = |ty: &str| {
            let text = item.stringForType(&NSString::from_str(ty))?;
            (text.length() <= LIMIT && board.changeCount() == count).then(|| text.to_string())
        };
        let input = read(kind)?;
        if kind == TEXT {
            // Arbitrary sentences containing a URL still do not qualify.
            return hamster_extract::identify_share(&input).ok();
        }
        let mut link = hamster_extract::identify(&input).ok()?;
        // Some apps publish a bare URL and a richer representation on the same item.
        // Never let the optional caption replace the explicit pasteboard destination.
        if link.site == "抖音"
            && link.video.is_some()
            && let Some(text) = read(TEXT)
            && let Ok(share) = hamster_extract::identify_share(&text)
            && share.url == link.url
        {
            link = share;
        }
        (board.changeCount() == count).then_some(link)
    }

    fn read_link(app: &AppHandle, revision: u64, count: isize, kind: &str) {
        let active = || with_monitor(app, |m| m.revision == revision && m.observed == Some(count));
        if !active() {
            return;
        }
        let board = NSPasteboard::generalPasteboard();
        let Some(item) = read_candidate(&board, count, kind) else {
            return;
        };
        if crate::is_saved(app, &item) || !active() || board.changeCount() != count {
            return;
        }

        let Some(window) = app.get_webview_window("clip") else {
            return;
        };
        let (Some(mtm), Ok(ptr)) = (MainThreadMarker::new(), window.ns_window()) else {
            return;
        };
        // SAFETY: Tauri's live window is an NSWindow on macOS. Use its borrowed
        // pointer only on the main thread, for the duration of this invocation.
        let Some(native) = (unsafe { ptr.cast::<NSWindow>().as_ref() }) else {
            return;
        };
        let pointer = NSEvent::mouseLocation();
        let screen = NSScreen::screens(mtm)
            .iter()
            .find(|screen| {
                let bounds = screen.frame();
                (bounds.min().x..bounds.max().x).contains(&pointer.x)
                    && (bounds.min().y..bounds.max().y).contains(&pointer.y)
            })
            .or_else(|| NSScreen::mainScreen(mtm));
        if let Some(screen) = screen {
            let corner = screen.visibleFrame().max();
            native.setFrameTopLeftPoint(NSPoint::new(
                corner.x - native.frame().size.width - 16.,
                corner.y - 12.,
            ));
        }
        native.setCollectionBehavior(
            Behavior::CanJoinAllSpaces
                | Behavior::Transient
                | Behavior::FullScreenAuxiliary
                | Behavior::IgnoresCycle,
        );
        native.setHidesOnDeactivate(false);
        native.setCanHide(false);
        let url = item.url.clone();
        with_monitor(app, |m| m.prompt = Some((item, Instant::now())));
        let _ = app.emit_to("clip", "clip-change", url);
        // Do not activate our app or take the keyboard from the source window.
        native.orderFrontRegardless();
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn detected(board: &NSPasteboard) -> Option<Metadata> {
            let count = board.changeCount();
            let (tx, rx) = std::sync::mpsc::channel();
            detect_candidate(board, move |result| {
                let _ = tx.send(result);
            });
            let kind = rx.recv_timeout(Duration::from_secs(4)).unwrap()?;
            assert!(read_candidate(board, count - 1, kind).is_none());
            read_candidate(board, count, kind)
        }

        #[test]
        #[ignore = "requires a running macOS pasteboard service"]
        fn private_pasteboard() {
            // Use a unique scratch board, never the user's general pasteboard.
            objc2::rc::autoreleasepool(|_| {
                let board = NSPasteboard::pasteboardWithUniqueName();
                let wiki = "https://zh.wikipedia.org/wiki/Wikipedia:%E9%A6%96%E9%A1%B5";
                let douyin = "https://v.douyin.com/iAbcd12/";
                let share = "6.32 复制打开抖音，看看【小明的作品】教你用电饭煲做蛋糕 #美食 https://v.douyin.com/iAbcd12/ 03/23 abc:/";
                for (input, kind, expect) in [
                    (wiki, TEXT, true),
                    (wiki, LINK, true),
                    ("https://zh.wikipedia.org/wiki/Wikipedia:首页", TEXT, true),
                    ("普通文本", TEXT, false),
                    ("see https://example.org/", TEXT, false),
                    ("聊天中提起 https://v.douyin.com/iAbcd12/", TEXT, false),
                    (
                        "复制打开抖音，看看【小明的作品】做蛋糕 https://example.org/",
                        TEXT,
                        false,
                    ),
                    (douyin, LINK, true),
                    ("https://example.org/\nhttps://example.net/", TEXT, false),
                    ("https://intranet/", TEXT, false),
                    ("http://127.0.0.1/", TEXT, false),
                    ("https://name:p@example.com/", TEXT, false),
                ] {
                    board.clearContents();
                    assert!(
                        board.setString_forType(
                            &NSString::from_str(input),
                            &NSString::from_str(kind)
                        )
                    );
                    assert_eq!(detected(&board).is_some(), expect, "{input}");
                }
                for explicit in [None, Some(douyin), Some("https://v.douyin.com/other/")] {
                    board.clearContents();
                    if let Some(link) = explicit {
                        assert!(board.setString_forType(
                            &NSString::from_str(link),
                            &NSString::from_str(LINK)
                        ));
                    }
                    assert!(
                        board.setString_forType(
                            &NSString::from_str(share),
                            &NSString::from_str(TEXT)
                        )
                    );
                    let candidate = detected(&board).expect("Douyin clipboard candidate");
                    assert_eq!(candidate.url, explicit.unwrap_or(douyin));
                    let video = candidate.video.unwrap();
                    if candidate.url == douyin {
                        assert!(video.from_share);
                        assert_eq!(video.author.as_deref(), Some("小明"));
                        assert_eq!(video.caption.as_deref(), Some("教你用电饭煲做蛋糕"));
                    } else {
                        assert!(!video.from_share);
                        assert!(video.author.is_none() && video.caption.is_none());
                    }
                }
                // SAFETY: this unique scratch board is ours, all callbacks have finished.
                unsafe {
                    let _: () = objc2::msg_send![&*board, releaseGlobally];
                }
            });
        }

        #[test]
        fn concealed_data_is_never_a_candidate() {
            assert_eq!(allowed_type([TEXT, LINK]), Some(LINK));
            assert_eq!(allowed_type(["public.png"]), None);
            for flag in [
                "org.nspasteboard.ConcealedType",
                "org.nspasteboard.TransientType",
                "org.nspasteboard.AutoGeneratedType",
                "de.petermaurer.TransientPasteboardType",
                "com.agilebits.onepassword",
                "com.1password",
                "public.file-url",
            ] {
                assert_eq!(allowed_type([TEXT, flag, LINK]), None);
                assert_eq!(allowed_type([LINK, TEXT, flag]), None);
            }
        }
    }
}
