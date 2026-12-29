//! Only the main window may request updates. The installer URL, signature and
//! target stay in Rust between the read-only check and explicit confirmation.
use crate::{main_only, store::Result};
use serde::Serialize;
use std::{path::Path, time::Duration};
use tauri::{Emitter, Manager, State, WebviewWindow};
use tauri_plugin_updater::{Error, Update, UpdaterExt};
use tokio::sync::Mutex;

#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

#[derive(Serialize)]
pub struct Info {
    version: String,
    supported: bool,
    reason: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Offer {
    version: String,
    notes: String,
}

#[derive(Clone, Serialize)]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
    installing: bool,
}

const BUSY: &str = "正在检查或安装更新，请稍后再试。";
const STALE: &str = "待安装的版本已变化，请重新检查更新。";

#[cfg(any(windows, test))]
fn windows_install(exe: &Path) -> bool {
    // The portable ZIP contains CyberHamster.exe, without an NSIS uninstaller.
    exe.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("cyber-hamster.exe"))
        && exe.with_file_name("uninstall.exe").is_file()
}

#[cfg(any(target_os = "macos", test))]
fn mac_app(exe: &Path) -> bool {
    exe.parent()
        .is_some_and(|dir| dir.ends_with("Contents/MacOS"))
        && exe
            .ancestors()
            .nth(3)
            .and_then(Path::extension)
            .is_some_and(|ext| ext == "app")
        && !exe
            .components()
            .any(|part| part.as_os_str() == "AppTranslocation")
        && !exe.starts_with("/Volumes/CyberHamster")
}

fn supported() -> std::result::Result<(), &'static str> {
    if cfg!(debug_assertions) {
        return Err("开发版本不安装正式版更新。");
    }
    let exe = std::env::current_exe().map_err(|_| "无法确认应用安装位置。")?;
    #[cfg(windows)]
    return windows_install(&exe)
        .then_some(())
        .ok_or("免安装版请从官网下载新版 ZIP，退出后解压替换。");
    #[cfg(target_os = "macos")]
    return mac_app(&exe)
        .then_some(())
        .ok_or("请先把赛博仓鼠拖到「应用程序」，再打开检查更新。");
    #[cfg(not(any(windows, target_os = "macos")))]
    Err("当前系统不支持应用内更新。")
}

#[tauri::command]
pub fn update_info(window: WebviewWindow) -> Result<Info> {
    main_only(&window)?;
    let reason = supported().err();
    Ok(Info {
        version: window.app_handle().package_info().version.to_string(),
        supported: reason.is_none(),
        reason,
    })
}

fn official_package(version: &str, url: &str) -> bool {
    let file = if cfg!(windows) {
        "CyberHamster-Windows-x64-Setup.exe"
    } else {
        "CyberHamster-macOS-universal.app.tar.gz"
    };
    version.bytes().all(|c| c.is_ascii_digit() || c == b'.')
        && url
            == format!(
                "https://github.com/wqlttt/cyber-hamster/releases/download/v{version}/{file}"
            )
}

#[tauri::command]
pub async fn check_update(
    window: WebviewWindow,
    pending: State<'_, Pending>,
) -> Result<Option<Offer>> {
    main_only(&window)?;
    supported()?;
    let mut slot = pending.0.try_lock().map_err(|_| BUSY)?;
    *slot = None;
    let updater = window
        .app_handle()
        .updater_builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| "无法读取更新配置。")?;
    let Some(mut update) = updater
        .check()
        .await
        .map_err(|_| "暂时无法获取版本信息，请检查网络后重试。")?
    else {
        return Ok(None);
    };
    if !official_package(&update.version, update.download_url.as_str())
        || update.signature.is_empty()
    {
        return Err("更新包信息有误，请稍后再试。".into());
    }
    // The plugin has distinct timeouts for the manifest and the installer.
    update.timeout = Some(Duration::from_secs(180));
    let offer = Offer {
        version: update.version.clone(),
        notes: update
            .body
            .as_deref()
            .unwrap_or_default()
            .chars()
            .take(1000)
            .collect(),
    };
    *slot = Some(update);
    Ok(Some(offer))
}

fn install_error(error: Error) -> String {
    match error {
        Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion
        | Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_) => "更新包签名或版本校验失败，已停止安装。".into(),
        Error::Network(_) | Error::Reqwest(_) => "更新包下载失败，请检查网络后重试。".into(),
        Error::PreviousAppNotRestored(path) => format!(
            "更新失败，旧版应用已保留在 {}，请从此处恢复。",
            path.display()
        ),
        _ => "安装失败，请检查应用目录的写入权限和可用空间后重试。".into(),
    }
}

#[tauri::command]
pub async fn install_update(
    window: WebviewWindow,
    pending: State<'_, Pending>,
    version: String,
) -> Result<()> {
    main_only(&window)?;
    supported()?;
    // Hold the guard through installation, so concurrent commands cannot
    // replace an approved update or launch a second installer.
    let mut slot = pending.0.try_lock().map_err(|_| BUSY)?;
    let update = slot
        .take()
        .filter(|update| update.version == version)
        .ok_or(STALE)?;
    let mut downloaded = 0;
    let mut last_report = 0;
    let report = |downloaded, total, installing| {
        let _ = window.emit_to(
            "main",
            "update-progress",
            Progress {
                downloaded,
                total,
                installing,
            },
        );
    };
    update
        .download_and_install(
            |chunk, total| {
                downloaded += chunk as u64;
                if last_report == 0
                    || downloaded - last_report >= 128 * 1024
                    || total == Some(downloaded)
                {
                    report(downloaded, total, false);
                    last_report = downloaded;
                }
            },
            || report(0, None, true),
        )
        .await
        .map_err(install_error)?;
    // The Windows updater starts NSIS with restart enabled, then exits.
    #[cfg(target_os = "macos")]
    window.app_handle().request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_applications_can_update() {
        let dir = tempfile::tempdir().unwrap();
        let installed = dir.path().join("cyber-hamster.exe");
        assert!(!windows_install(&installed));
        std::fs::write(dir.path().join("uninstall.exe"), []).unwrap();
        assert!(windows_install(&installed));
        assert!(!windows_install(&dir.path().join("CyberHamster.exe")));
        assert!(mac_app(Path::new(
            "/Applications/CyberHamster.app/Contents/MacOS/cyber-hamster"
        )));
        for path in [
            "/tmp/target/release/cyber-hamster",
            "/Volumes/CyberHamster/CyberHamster.app/Contents/MacOS/cyber-hamster",
            "/tmp/AppTranslocation/id/CyberHamster.app/Contents/MacOS/cyber-hamster",
        ] {
            assert!(!mac_app(Path::new(path)));
        }
    }

    #[test]
    fn only_accept_the_versioned_release_for_this_platform() {
        let base = "https://github.com/wqlttt/cyber-hamster/releases/download/v0.6.3/";
        let url = format!(
            "{base}{}",
            if cfg!(windows) {
                "CyberHamster-Windows-x64-Setup.exe"
            } else {
                "CyberHamster-macOS-universal.app.tar.gz"
            }
        );
        assert!(official_package("0.6.3", &url));
        assert!(!official_package("0.6.4", &url));
        assert!(!official_package(
            "0.6.3",
            &url.replace("github.com", "example.com")
        ));
        assert!(!official_package(
            "0.6.3",
            &url.replace("https://", "http://")
        ));
        assert!(!official_package("0.6.3", &format!("{url}?redirect=1")));
    }

    #[test]
    fn update_requires_a_signature_that_binds_the_version() {
        let config: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater: tauri_plugin_updater::Config =
            serde_json::from_value(config["plugins"]["updater"].clone()).unwrap();
        assert!(updater.require_signed_version);
        assert!(!updater.allow_downgrades);
        assert!(!updater.pubkey.is_empty());
        assert_eq!(
            updater.endpoints[0].as_str(),
            "https://github.com/wqlttt/cyber-hamster/releases/latest/download/latest.json"
        );
    }
}
