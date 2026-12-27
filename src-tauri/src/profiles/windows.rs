//! Per-user, local-machine generic credentials. The blob also binds the key to its endpoint.
use super::{KEYCHAIN_ERROR, Keychain, Result, Vault};
use windows_sys::Win32::{
    Foundation::{ERROR_NOT_FOUND, GetLastError},
    Security::Credentials::{
        CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
        CredDeleteW, CredFree, CredReadW, CredWriteW,
    },
};

fn target(id: &str) -> Result<Vec<u16>> {
    let id = uuid::Uuid::parse_str(id).map_err(|_| KEYCHAIN_ERROR)?;
    Ok(format!("app.cyberhamster.desktop.ai/{id}\0")
        .encode_utf16()
        .collect())
}

impl Vault for Keychain {
    fn read(&self, id: &str) -> Result<Option<Vec<u8>>> {
        let name = target(id)?;
        let mut ptr = std::ptr::null_mut();
        // CredReadW owns a single allocation that includes the blob. Copy before freeing it.
        unsafe {
            if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) == 0 {
                return if GetLastError() == ERROR_NOT_FOUND {
                    Ok(None)
                } else {
                    Err(KEYCHAIN_ERROR.into())
                };
            }
            let item = &*ptr;
            let result = if item.CredentialBlob.is_null()
                || item.CredentialBlobSize == 0
                || item.CredentialBlobSize > CRED_MAX_CREDENTIAL_BLOB_SIZE
            {
                Err(KEYCHAIN_ERROR.into())
            } else {
                Ok(Some(
                    std::slice::from_raw_parts(
                        item.CredentialBlob,
                        item.CredentialBlobSize as usize,
                    )
                    .to_vec(),
                ))
            };
            CredFree(ptr.cast());
            result
        }
    }
    fn write(&self, id: &str, bytes: Option<&[u8]>) -> Result<()> {
        let mut name = target(id)?;
        let ok = if let Some(bytes) = bytes {
            if bytes.len() > CRED_MAX_CREDENTIAL_BLOB_SIZE as usize {
                return Err("密钥和服务地址超出 Windows 凭据容量，请选择仅本次使用。".into());
            }
            let value = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: name.as_mut_ptr(),
                CredentialBlobSize: bytes.len() as u32,
                CredentialBlob: bytes.as_ptr().cast_mut(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            // CredWriteW only reads the buffers and returns before either is dropped.
            unsafe { CredWriteW(&value, 0) != 0 }
        } else {
            unsafe {
                CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) != 0
                    || GetLastError() == ERROR_NOT_FOUND
            }
        };
        ok.then_some(()).ok_or_else(|| KEYCHAIN_ERROR.into())
    }
}

#[cfg(test)]
#[test]
fn isolated_windows_vault_roundtrip() {
    let id = uuid::Uuid::new_v4().to_string();
    let vault = Keychain;
    assert!(vault.read(&id).unwrap().is_none());
    vault.write(&id, Some(b"test-only")).unwrap();
    let saved = vault.read(&id);
    vault.write(&id, None).unwrap();
    assert_eq!(saved.unwrap().unwrap(), b"test-only");
    assert!(vault.read(&id).unwrap().is_none());
}
