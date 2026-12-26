//! Observe the Windows clipboard sequence number. Only inspect new, eligible
//! Unicode text; do not retain the raw input or fetch a URL before confirmation.
use super::{AppHandle, LIFETIME, LIMIT, Metadata, decode_windows_text};
use std::{
    ptr::null_mut,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{Emitter, Manager, PhysicalPosition};
use windows_sys::{
    Win32::{
        Foundation::{GlobalFree, HWND},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
                IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            Ole::{CF_HDROP, CF_UNICODETEXT},
        },
        UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, ShowWindowAsync},
    },
    core::w,
};

const TEXT: u32 = CF_UNICODETEXT as u32;

#[derive(Default)]
struct Monitor {
    seen: Option<u32>,
    revision: u64,
    prompt: Option<(Metadata, Instant)>,
}

fn state<T>(app: &AppHandle, f: impl FnOnce(&mut Monitor) -> T) -> T {
    let state = app.state::<Mutex<Monitor>>();
    let mut m = state.lock().unwrap_or_else(|err| err.into_inner());
    f(&mut m)
}

fn sequence() -> u32 {
    // SAFETY: This query takes no arguments and does not access clipboard data.
    unsafe { GetClipboardSequenceNumber() }
}

// Never hold the clipboard across an await or across database and window calls.
struct Clipboard;
impl Clipboard {
    fn open(owner: HWND) -> Option<Self> {
        // SAFETY: A read does not need an owner. Writes use the live main window.
        if unsafe { OpenClipboard(owner) } != 0 {
            Some(Self)
        } else {
            None
        }
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: Every successful OpenClipboard is paired on the same thread.
        unsafe {
            CloseClipboard();
        }
    }
}

fn allowed(_board: &Clipboard) -> bool {
    // SAFETY: All registered names are static NUL-terminated strings. Fail
    // closed if a privacy marker cannot be registered or its value cannot be read.
    unsafe {
        if IsClipboardFormatAvailable(TEXT) == 0 || IsClipboardFormatAvailable(CF_HDROP as u32) != 0
        {
            return false;
        }
        for name in [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("Clipboard Viewer Ignore"),
            w!("Clipboard History Ignore"),
        ] {
            let fmt = RegisterClipboardFormatW(name);
            if fmt == 0 || IsClipboardFormatAvailable(fmt) != 0 {
                return false;
            }
        }
        for name in [
            w!("CanIncludeInClipboardHistory"),
            w!("CanUploadToCloudClipboard"),
        ] {
            let fmt = RegisterClipboardFormatW(name);
            if fmt == 0 {
                return false;
            }
            if IsClipboardFormatAvailable(fmt) != 0 {
                let mem = GetClipboardData(fmt);
                if mem.is_null() || GlobalSize(mem) < size_of::<u32>() {
                    return false;
                }
                let ptr = GlobalLock(mem).cast::<u32>();
                if ptr.is_null() {
                    return false;
                }
                let flag = ptr.read_unaligned();
                GlobalUnlock(mem);
                if flag != 1 {
                    return false;
                }
            }
        }
        true
    }
}

// None means another application still holds the clipboard. Retry on the next tick.
fn read(count: u32) -> Option<Option<Metadata>> {
    let board = Clipboard::open(null_mut())?;
    if sequence() != count || !allowed(&board) {
        return Some(None);
    }
    // SAFETY: The clipboard owns the handle. Bound the read by the locked block's
    // actual size and copy the text before unlocking and closing the clipboard.
    let text = unsafe {
        let mem = GetClipboardData(TEXT);
        if mem.is_null() {
            return Some(None);
        }
        let n = (GlobalSize(mem) / size_of::<u16>()).min(LIMIT + 1);
        if n == 0 {
            return Some(None);
        }
        let ptr = GlobalLock(mem).cast::<u16>();
        if ptr.is_null() {
            return Some(None);
        }
        let text = decode_windows_text(std::slice::from_raw_parts(ptr, n));
        GlobalUnlock(mem);
        text
    };
    drop(board);
    Some(text.and_then(|s| hamster_extract::identify_share(&s).ok()))
}

pub fn copy(app: &AppHandle, text: &str) -> Result<(), String> {
    let hwnd = app
        .get_webview_window("main")
        .ok_or("无法访问主窗口")?
        .hwnd()
        .map_err(|_| "无法访问主窗口")?
        .0;
    let units: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let board = Clipboard::open(hwnd).ok_or("剪贴板正忙，请重试")?;
    // SAFETY: Moveable storage transfers to Windows only on success. Prepare the
    // complete buffer before clearing the clipboard and free it on every failure.
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(units.as_slice()));
        if mem.is_null() {
            return Err("无法分配剪贴板内存".into());
        }
        let ptr = GlobalLock(mem).cast::<u16>();
        if ptr.is_null() {
            GlobalFree(mem);
            return Err("无法写入剪贴板".into());
        }
        ptr.copy_from_nonoverlapping(units.as_ptr(), units.len());
        GlobalUnlock(mem);
        if EmptyClipboard() == 0 || SetClipboardData(TEXT, mem).is_null() {
            GlobalFree(mem);
            return Err("无法写入剪贴板".into());
        }
    }
    state(app, |m| m.seen = m.seen.map(|_| sequence()));
    drop(board);
    dismiss(app);
    Ok(())
}

pub fn current(app: &AppHandle) -> Option<Metadata> {
    state(app, |m| {
        let (item, when) = m.prompt.as_ref()?;
        (when.elapsed() < LIFETIME && m.seen == Some(sequence())).then(|| item.clone())
    })
}

pub fn dismiss(app: &AppHandle) {
    let visible = state(app, |m| {
        m.revision += 1;
        m.prompt.take().is_some()
    });
    if visible && let Some(window) = app.get_webview_window("clip") {
        if let Ok(hwnd) = window.hwnd() {
            // SAFETY: Both transitions use the same live native popup. Bypassing
            // Tao only for show would leave its cached visibility set to hidden.
            unsafe {
                ShowWindowAsync(hwnd.0, SW_HIDE);
            }
        }
        let _ = app.emit_to("clip", "clip-change", "");
    }
}

pub fn set_enabled(app: &AppHandle, enabled: bool) {
    if enabled != state(app, |m| m.seen.is_some()) {
        state(app, |m| m.seen = enabled.then(sequence));
        dismiss(app);
    }
}

fn show(app: &AppHandle, item: Metadata, revision: u64, count: u32) {
    let Some(window) = app.get_webview_window("clip") else {
        return;
    };
    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    if let Ok(p) = window.cursor_position()
        && let Ok(Some(screen)) = window.monitor_from_point(p.x, p.y)
    {
        let area = screen.work_area();
        let scale = screen.scale_factor();
        let x = area.position.x + (area.size.width as i32 - (384.0 * scale).round() as i32).max(0);
        let y = area.position.y + (12.0 * scale).round() as i32;
        let _ = window.set_position(PhysicalPosition::new(x, y));
    }
    let url = item.url.clone();
    if !state(app, |m| {
        if m.revision != revision || m.seen != Some(count) || sequence() != count {
            return false;
        }
        m.prompt = Some((item, Instant::now()));
        true
    }) {
        return;
    }
    let _ = app.emit_to("clip", "clip-change", url);
    // SAFETY: Use our existing popup without activating it or taking keyboard focus.
    unsafe {
        ShowWindow(hwnd.0, SW_SHOWNOACTIVATE);
    }
}

pub fn start(app: AppHandle, enabled: bool) {
    app.manage(Mutex::new(Monitor::default()));
    set_enabled(&app, enabled);
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(500)).await;
            let Some(last) = state(&app, |m| m.seen) else {
                continue;
            };
            let count = sequence();
            if count == last {
                if state(&app, |m| {
                    m.prompt
                        .as_ref()
                        .is_some_and(|(_, since)| since.elapsed() >= LIFETIME)
                }) {
                    dismiss(&app);
                }
                continue;
            }
            dismiss(&app);
            let rev = state(&app, |m| m.revision);
            let handle = app.clone();
            let Ok(Some(item)) = tauri::async_runtime::spawn_blocking(move || {
                if !state(&handle, |m| m.revision == rev && m.seen == Some(last)) {
                    return None;
                }
                read(count)
            })
            .await
            else {
                continue;
            };
            if !state(&app, |m| {
                if m.revision != rev || m.seen != Some(last) || count != sequence() {
                    return false;
                }
                m.seen = Some(count);
                true
            }) {
                continue;
            }
            if let Some(item) = item
                && !crate::is_saved(&app, &item)
            {
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || show(&handle, item, rev, count));
            }
        }
    });
}
