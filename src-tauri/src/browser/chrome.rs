//! Chrome's unpacked, offline install path. The host registration lives separately:
//! a directory on disk does not tell us whether Chrome has loaded the extension.
use serde::Serialize;
use serde_json::Value;
use std::{
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{LazyLock, Mutex},
};

const FOLDER: &str = "ReadingExtension";
const BLOCKED: &str = "插件目录中有其他文件、修改或更新的版本，已保留原目录。请先检查目录。";
const IO_ERROR: &str = "未能准备 Chrome 插件文件，请检查本机目录权限和可用空间。";
const MANUAL: &str = "未能启动 Google Chrome，请手动打开 Chrome 完成安装。";

// Explicitly include runtime assets only. This also works for the portable EXE.
macro_rules! bundle {
    ($($name:literal),* $(,)?) => {
        const FILES: &[(&str, &[u8])] = &[$(
            ($name, include_bytes!(concat!("../../../extension/", $name))),
        )*];
    };
}
bundle!(
    "manifest.json",
    "background.js",
    "bookmark-panel.js",
    "bookmarks.js",
    "chrome-connection.js",
    "chrome-article.js",
    "floating.js",
    "hover.js",
    "icons/128.png",
    "icons/32.png",
    "icons/coast.webp",
    "import.js",
    "panels.js",
    "popup.css",
    "popup.html",
    "popup.js",
    "tracker.js",
);
static MANIFEST: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_slice(FILES[0].1).expect("bundled Chrome manifest"));

#[derive(Serialize)]
pub(super) struct Info {
    pub state: &'static str,
    pub version: String,
    pub path: String,
}

pub(super) fn version(text: &str) -> Option<[u16; 4]> {
    let mut values = [0; 4];
    for (i, part) in text.split('.').enumerate() {
        if !part.bytes().all(|b| b.is_ascii_digit()) || (part.len() > 1 && part.starts_with('0')) {
            return None;
        }
        *values.get_mut(i)? = part.parse().ok()?;
    }
    Some(values)
}

fn regular(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false; // FILE_ATTRIBUTE_REPARSE_POINT, including junctions
        }
    }
    meta.is_file() || meta.is_dir()
}

// Refuse unknown paths and links before reading any files. Chrome may maintain
// its own _metadata files and Finder may add a .DS_Store to the folder.
fn check_layout(dir: &Path, prefix: &str) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        let meta = fs::symlink_metadata(&path)?;
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(io::ErrorKind::InvalidData)?;
        if !regular(&meta) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if meta.is_dir() && prefix.is_empty() && matches!(name, "icons" | "_metadata") {
            check_layout(&path, &format!("{name}/"))?;
        } else if !meta.is_file()
            || !(name == ".DS_Store"
                || prefix == "_metadata/"
                || FILES
                    .iter()
                    .any(|(file, _)| file.strip_prefix(prefix) == Some(name)))
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}

fn inspect(dir: &Path) -> io::Result<&'static str> {
    let parent = fs::symlink_metadata(dir)?;
    if !regular(&parent) || !parent.is_dir() {
        return Ok("blocked");
    }
    let path = dir.join(FOLDER);
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok("available"),
        Ok(meta) if meta.is_dir() && regular(&meta) => (),
        _ => return Ok("blocked"),
    }
    check_layout(&path, "")?;
    let manifest = path.join("manifest.json");
    if manifest.metadata()?.len() > 65536 {
        return Ok("blocked");
    }
    let old: Value = serde_json::from_slice(&fs::read(manifest)?)?;
    if old["key"] != MANIFEST["key"]
        || old["name"] != MANIFEST["name"]
        || old["manifest_version"] != MANIFEST["manifest_version"]
    {
        return Ok("blocked");
    }
    if let (Some(local), Some(current)) = (
        old["version"].as_str().and_then(version),
        MANIFEST["version"].as_str().and_then(version),
    ) && local < current
    {
        return Ok("outdated");
    }
    for (name, expected) in FILES {
        let file = path.join(name);
        if file.metadata()?.len() != expected.len() as u64 || fs::read(file)? != *expected {
            return Ok("blocked");
        }
    }
    Ok("installed")
}

pub(super) fn info(dir: &Path) -> Info {
    Info {
        state: inspect(dir).unwrap_or("blocked"),
        version: MANIFEST["version"].as_str().unwrap_or_default().to_owned(),
        path: dir.join(FOLDER).to_string_lossy().into_owned(),
    }
}

pub(super) fn prepare(dir: &Path, update: bool) -> Result<(), String> {
    static WRITER: Mutex<()> = Mutex::new(());
    let _guard = WRITER.lock().map_err(|_| IO_ERROR)?;
    let upgrade = match info(dir).state {
        "installed" => return Ok(()),
        "available" => false,
        "outdated" if update => true,
        "outdated" => return Err("发现旧版插件，请确认备份并更新。".into()),
        _ => return Err(BLOCKED.into()),
    };
    let stage = tempfile::Builder::new()
        .prefix(".chrome-")
        .tempdir_in(dir)
        .map_err(|_| IO_ERROR)?;
    fs::create_dir(stage.path().join("icons")).map_err(|_| IO_ERROR)?;
    for (name, data) in FILES {
        fs::write(stage.path().join(name), data).map_err(|_| IO_ERROR)?;
    }
    let path = dir.join(FOLDER);
    let backup = dir.join(format!("ReadingExtension-backup-{}", uuid::Uuid::new_v4()));
    if upgrade {
        fs::rename(&path, &backup).map_err(|_| IO_ERROR)?;
    }
    if fs::rename(stage.path(), &path).is_err() {
        if upgrade && (path.try_exists().unwrap_or(true) || fs::rename(&backup, &path).is_err()) {
            return Err(format!("更新未完成，旧版保留在 {}", backup.display()));
        }
        return Err(IO_ERROR.into());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn executable() -> Option<PathBuf> {
    let bin = "Google Chrome.app/Contents/MacOS/Google Chrome";
    [
        Some(PathBuf::from("/Applications")),
        dirs::home_dir().map(|d| d.join("Applications")),
    ]
    .into_iter()
    .flatten()
    .map(|d| d.join(bin))
    .find(|p| p.is_file())
}

#[cfg(windows)]
fn executable() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(|p| PathBuf::from(p).join(r"Google\Chrome\Application\chrome.exe"))
        .find(|p| p.is_absolute() && p.is_file())
}

#[cfg(not(any(target_os = "macos", windows)))]
fn executable() -> Option<PathBuf> {
    None
}

pub(super) fn available() -> bool {
    executable().is_some()
}

fn destination(store_id: Option<&str>) -> Result<String, String> {
    match store_id {
        None => Ok("chrome://extensions/".into()),
        Some(id) if id.len() == 32 && id.bytes().all(|b| (b'a'..=b'p').contains(&b)) => {
            Ok(format!("https://chromewebstore.google.com/detail/{id}"))
        }
        _ => Err("Chrome 扩展商店地址配置无效。".into()),
    }
}

pub(super) fn open_chrome(store_id: Option<&str>) -> Result<(), String> {
    launch(&destination(store_id)?)
}

pub(super) fn open_bookmark(url: &str) -> Result<(), String> {
    launch(&hamster_extract::identify(url)?.url)
}

fn launch(url: &str) -> Result<(), String> {
    let mut child = Command::new(executable().ok_or(MANUAL)?)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| MANUAL)?;
    // Chrome can either forward the request or become a long-lived browser.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

pub(super) fn reveal(dir: &Path) -> Result<(), String> {
    let path = dir.join(FOLDER);
    if info(dir).state != "installed" {
        return Err(BLOCKED.into());
    }
    #[cfg(windows)]
    let result = crate::windows::open(path.to_str().ok_or(IO_ERROR)?);
    #[cfg(not(windows))]
    let result = Command::new("/usr/bin/open")
        .arg("-R")
        .arg(&path)
        .status()
        .ok()
        .filter(|s| s.success())
        .ok_or(());
    result
        .map(|_| ())
        .map_err(|_| "未能显示插件目录，请手动打开上面的路径。".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_fixed_browser_destination_or_a_store_id_is_allowed() {
        assert_eq!(destination(None).unwrap(), "chrome://extensions/");
        let id = "bdiijngckjjifdbobbhmhddpficclkaf";
        assert_eq!(
            destination(Some(id)).unwrap(),
            format!("https://chromewebstore.google.com/detail/{id}")
        );
        for invalid in [
            "",
            "--new-window",
            "https://example.org",
            "abcdefghijklmnopqrstuvwxyz012345",
        ] {
            assert!(destination(Some(invalid)).is_err());
        }
    }

    #[test]
    fn the_folder_is_only_prepared_on_request_and_matches_the_runtime_bundle() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let folder = dir.join(FOLDER);
        assert_eq!(info(dir).state, "available");
        assert_eq!(Path::new(&info(dir).path), folder);
        assert!(!folder.exists());
        prepare(dir, false).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../extension");
        for sub in ["", "icons"] {
            for entry in fs::read_dir(source.join(sub)).unwrap() {
                let path = entry.unwrap().path();
                if path.is_file()
                    && matches!(
                        path.extension().and_then(|s| s.to_str()),
                        Some("js" | "html" | "css" | "json" | "png" | "webp")
                    )
                {
                    let installed = folder.join(path.strip_prefix(&source).unwrap());
                    assert_eq!(fs::read(installed).unwrap(), fs::read(path).unwrap());
                }
            }
        }
        fs::write(folder.join(".DS_Store"), b"Finder").unwrap();
        fs::create_dir(folder.join("_metadata")).unwrap();
        fs::write(folder.join("_metadata/verified_contents.json"), b"[]").unwrap();
        assert_eq!(info(dir).state, "installed");
        prepare(dir, true).unwrap();
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
        assert_eq!(fs::read(folder.join(".DS_Store")).unwrap(), b"Finder");
    }

    fn old_folder(dir: &Path) -> PathBuf {
        prepare(dir, false).unwrap();
        let folder = dir.join(FOLDER);
        let mut old = MANIFEST.clone();
        old["version"] = json!("0.2.1");
        fs::write(folder.join("manifest.json"), old.to_string()).unwrap();
        fs::write(folder.join("popup.js"), b"previous version").unwrap();
        folder
    }

    #[test]
    fn upgrading_requires_consent_and_retains_original_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let folder = old_folder(dir);
        assert_eq!(info(dir).state, "outdated");
        assert!(prepare(dir, false).is_err());
        assert_eq!(
            fs::read(folder.join("popup.js")).unwrap(),
            b"previous version"
        );
        prepare(dir, true).unwrap();
        assert_eq!(info(dir).state, "installed");
        let backup = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p != &folder)
            .unwrap();
        assert_eq!(
            fs::read(backup.join("popup.js")).unwrap(),
            b"previous version"
        );
    }

    #[test]
    fn foreign_or_modified_files_are_never_silently_replaced() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let folder = old_folder(dir);
        let manifest = folder.join("manifest.json");
        let mut foreign = MANIFEST.clone();
        foreign["version"] = json!("0.2.1");
        foreign["key"] = json!("not-our-key");
        let mut newer = MANIFEST.clone();
        newer["version"] = json!("60000.0");
        for value in [
            foreign.to_string(),
            newer.to_string(),
            "{}".to_owned(),
            MANIFEST.to_string(),
        ] {
            fs::write(&manifest, &value).unwrap();
            assert_eq!(info(dir).state, "blocked");
            assert!(prepare(dir, true).is_err());
            assert_eq!(fs::read_to_string(&manifest).unwrap(), value);
        }
        fs::write(&manifest, FILES[0].1).unwrap();
        assert!(prepare(dir, true).is_err());
        assert_eq!(
            fs::read(folder.join("popup.js")).unwrap(),
            b"previous version"
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_block_preparation_even_if_they_point_to_a_valid_directory() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let folder = old_folder(other.path());
        std::os::unix::fs::symlink(&folder, root.path().join(FOLDER)).unwrap();
        assert!(prepare(root.path(), true).is_err());
        std::os::unix::fs::symlink(&folder, folder.join("icons/link")).unwrap();
        assert!(prepare(other.path(), true).is_err());
        assert_eq!(
            fs::read(folder.join("popup.js")).unwrap(),
            b"previous version"
        );
    }
}
