//! Native Windows integration. Links are validated by the caller and never
//! interpolated into a shell command.
use std::{
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr::{null, null_mut},
};
use tauri::App;
use windows_sys::{
    Win32::{
        Foundation::WAIT_OBJECT_0,
        System::Threading::{
            CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForSingleObject,
        },
        UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::w,
};

pub fn open(url: &str) -> Result<(), String> {
    let url: Vec<_> = url.encode_utf16().chain([0]).collect();
    // SAFETY: Both strings are NUL terminated. No parameters or working directory.
    let result = unsafe {
        ShellExecuteW(
            null_mut(),
            w!("open"),
            url.as_ptr(),
            null_mut(),
            null_mut(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        return Err("未能打开链接，请检查默认浏览器".into());
    }
    Ok(())
}

// A session-local auto-reset event tells the owning process to restore
// its own window. Directly showing a foreign HWND desynchronizes Tao's state.
const SHOW_EVENT: *const u16 = if cfg!(debug_assertions) {
    w!("Local\\app.cyberhamster.desktop.ShowMain.development")
} else {
    w!("Local\\app.cyberhamster.desktop.ShowMain")
};

pub fn activate_existing() -> bool {
    // SAFETY: The name is static and a successful open returns an owned handle.
    unsafe {
        let raw = OpenEventW(EVENT_MODIFY_STATE, 0, SHOW_EVENT);
        if raw.is_null() {
            return false;
        }
        let event = OwnedHandle::from_raw_handle(raw);
        SetEvent(event.as_raw_handle()) != 0
    }
}

pub fn setup(app: &App) -> tauri::Result<()> {
    // SAFETY: Use the default security descriptor and non-inheritable handle.
    let event = unsafe {
        let raw = CreateEventW(null(), 0, 0, SHOW_EVENT);
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().into());
        }
        OwnedHandle::from_raw_handle(raw)
    };
    let handle = app.handle().clone();
    std::thread::Builder::new()
        .name("window-activation".into())
        .spawn(move || {
            // SAFETY: The waiter owns its handle for the full lifetime of the app.
            while unsafe { WaitForSingleObject(event.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
                crate::show_main(&handle);
            }
        })?;
    Ok(())
}
