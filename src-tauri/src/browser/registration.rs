//! Per-browser, current-user native messaging registration.
use super::{HOST, ORIGIN, origins};
use crate::store::Result;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const CONFLICT: &str = "已有其他同名的浏览器连接配置，未覆盖。";
const IO_ERROR: &str = "无法更新浏览器连接，请检查当前用户的目录权限。";

#[cfg(target_os = "macos")]
fn location(_dir: &Path, edge: bool) -> Option<PathBuf> {
    let browser = if edge {
        "Microsoft Edge"
    } else {
        "Google/Chrome"
    };
    Some(
        dirs::data_dir()?
            .join(browser)
            .join("NativeMessagingHosts")
            .join(format!("{HOST}.json")),
    )
}

#[cfg(windows)]
fn location(dir: &Path, edge: bool) -> Option<PathBuf> {
    // Separate files so disconnecting one browser cannot disable the other.
    let browser = if edge { "edge" } else { "chrome" };
    Some(dir.join(format!("{HOST}.{browser}.json")))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn location(_: &Path, _: bool) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn registry_path(edge: bool) -> String {
    let browser = if edge {
        r"Microsoft\Edge"
    } else {
        r"Google\Chrome"
    };
    format!(r"Software\{browser}\NativeMessagingHosts\{HOST}")
}

pub(super) fn registered(dir: &Path, exe: &Path, edge: bool) -> bool {
    let Some(path) = location(dir, edge) else {
        return false;
    };
    #[cfg(windows)]
    {
        let Ok(value) = windows_registry::CURRENT_USER
            .open(registry_path(edge))
            .and_then(|k| k.get_string(""))
        else {
            return false;
        };
        if Some(value.as_str()) != path.to_str() {
            return false;
        }
    }
    matches!(read(&path), Ok(Some(value)) if value["allowed_origins"] == json!(origins(edge)) && value["path"].as_str().is_some_and(|s| Path::new(s) == exe))
}

pub(super) fn register(dir: &Path, exe: &Path, edge: bool) -> Result<()> {
    if !exe.is_absolute() || !exe.is_file() {
        return Err("找不到赛博仓鼠程序。".into());
    }
    configure(dir, Some(exe), edge)
}

pub(super) fn unregister(dir: &Path, edge: bool) -> Result<()> {
    configure(dir, None, edge)
}

fn read(path: &Path) -> Result<Option<Value>> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(IO_ERROR.into()),
        Ok(meta) => meta,
    };
    if !meta.is_file() || meta.len() > 32 * 1024 {
        return Err(CONFLICT.into());
    }
    let bytes = fs::read(path).map_err(|_| IO_ERROR)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| CONFLICT)?;
    if value["name"] != HOST
        || value["type"] != "stdio"
        || (value["allowed_origins"] != json!([ORIGIN])
            && value["allowed_origins"] != json!(origins(false)))
    {
        return Err(CONFLICT.into());
    }
    Ok(Some(value))
}

fn write(path: &Path, value: Option<&Value>, replace: bool) -> Result<()> {
    let Some(data) = value else {
        return fs::remove_file(path).map_err(|_| IO_ERROR.into());
    };
    let dir = path.parent().ok_or(IO_ERROR)?;
    fs::create_dir_all(dir).map_err(|_| IO_ERROR)?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(|_| IO_ERROR)?;
    file.write_all(data.to_string().as_bytes())
        .map_err(|_| IO_ERROR)?;
    if replace {
        file.persist(path)
    } else {
        file.persist_noclobber(path)
    }
    .map_err(|_| IO_ERROR)?;
    Ok(())
}

fn configure(dir: &Path, exe: Option<&Path>, edge: bool) -> Result<()> {
    let path = location(dir, edge).ok_or(IO_ERROR)?;
    #[cfg(windows)]
    let apply = || registry(&path, edge, exe.is_some());
    #[cfg(not(windows))]
    let apply = || Ok(());
    set_manifest(&path, exe, edge, apply)
}

fn set_manifest(
    path: &Path,
    exe: Option<&Path>,
    edge: bool,
    apply: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let old = read(path)?;
    let next = match exe {
        Some(exe) => Some(json!({
            "name": HOST,
            "description": "CyberHamster reading import",
            "path": exe.to_str().ok_or(IO_ERROR)?,
            "type": "stdio",
            "allowed_origins": origins(edge),
        })),
        None => None,
    };
    if old != next {
        write(path, next.as_ref(), old.is_some())?;
    }
    if let Err(error) = apply() {
        if old != next {
            write(path, old.as_ref(), next.is_some())?;
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn registry(file: &Path, edge: bool, enable: bool) -> Result<()> {
    use windows_registry::CURRENT_USER;
    const REG_ERROR: &str = "无法更改当前用户的浏览器注册表设置。";
    // HRESULT_FROM_WIN32(ERROR_FILE_NOT_FOUND)
    const MISSING: i32 = 0x80070002u32 as i32;
    let path = file.to_str().ok_or(IO_ERROR)?;
    let mut options = CURRENT_USER.options();
    options.read().write();
    if enable {
        options.create();
    }
    let key = match options.open(registry_path(edge)) {
        Ok(key) => key,
        Err(e) if e.code().0 == MISSING && !enable => return Ok(()),
        Err(_) => return Err(REG_ERROR.into()),
    };
    match key.get_string("") {
        Ok(current) if current == path => {
            if !enable {
                key.remove_value("").map_err(|_| REG_ERROR)?;
            }
        }
        Err(e) if e.code().0 == MISSING => {
            if enable {
                key.set_string("", path).map_err(|_| REG_ERROR)?;
            }
        }
        _ => return Err(CONFLICT.into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn browsers_have_distinct_registration_paths() {
        let dir = tempfile::tempdir().unwrap();
        let chrome = location(dir.path(), false).unwrap();
        let edge = location(dir.path(), true).unwrap();
        assert_ne!(chrome, edge);
        #[cfg(target_os = "macos")]
        {
            assert!(chrome.ends_with(format!("Google/Chrome/NativeMessagingHosts/{HOST}.json")));
            assert!(edge.ends_with(format!("Microsoft Edge/NativeMessagingHosts/{HOST}.json")));
        }
        #[cfg(windows)]
        assert_ne!(registry_path(false), registry_path(true));
    }

    #[test]
    fn only_authorizes_our_extension_and_can_reconnect_or_disconnect() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test/host.json");
        let exe = dir.path().join("仓鼠 test");
        for _ in 0..2 {
            set_manifest(&path, Some(&exe), false, || Ok(())).unwrap();
        }
        let data = read(&path).unwrap().unwrap();
        assert_eq!(data["name"], HOST);
        assert_eq!(data["type"], "stdio");
        assert_eq!(data["path"], json!(exe));
        assert_eq!(data["allowed_origins"], json!(origins(false)));
        let moved = dir.path().join("moved");
        assert!(set_manifest(&path, Some(&moved), false, || Err("failed".into())).is_err());
        assert_eq!(read(&path).unwrap().unwrap(), data);
        set_manifest(&path, Some(&moved), false, || Ok(())).unwrap();
        assert_eq!(read(&path).unwrap().unwrap()["path"], json!(moved));
        for _ in 0..2 {
            set_manifest(&path, None, false, || Ok(())).unwrap();
        }
        assert!(!path.exists());
    }

    #[test]
    fn another_host_is_not_modified() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("other.json");
        let foreign = json!({"name": HOST,"type":"stdio","allowed_origins":[ORIGIN, "chrome-extension://untrusted/"]});
        fs::write(&path, foreign.to_string()).unwrap();
        assert!(set_manifest(&path, Some(dir.path()), false, || Ok(())).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), foreign.to_string());
        fs::write(&path, b"other").unwrap();
        assert!(set_manifest(&path, Some(dir.path()), false, || Ok(())).is_err());
        assert!(set_manifest(&path, None, false, || Ok(())).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"other");
    }
}
