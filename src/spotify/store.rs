//! The Spotify sign-in is stored only in Windows Credential Manager: it is neither in config.json nor in
//! the log. The access token (lives for an hour) is not written here – it is only in memory.

use super::Fault;
use serde::{Deserialize, Serialize};

/// A debug build has its own entry, so that checks do not touch the real sign-in.
pub(super) const TARGET: &str = if cfg!(debug_assertions) { "Nota debug/Spotify" } else { "Nota/Spotify" };

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub(super) struct Stored {
    pub client_id: String,
    pub refresh: String,
    /// Granted scopes: reading is enough for the import, Spotify mode needs more.
    #[serde(default)]
    pub scope: String,
    /// Account id: it tells own playlists from other people's saved ones.
    pub user: String,
    pub name: String,
}

#[cfg(windows)]
mod vault {
    use ::windows::{
        core::{HSTRING, PWSTR},
        Win32::{
            Foundation::ERROR_NOT_FOUND,
            Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC},
        },
    };

    pub fn write(target: &str, secret: &[u8]) -> ::windows::core::Result<()> {
        let target = HSTRING::from(target);
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_ptr().cast_mut()),
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_ptr().cast_mut(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            ..Default::default()
        };
        unsafe { CredWriteW(&credential, 0) }
    }

    pub fn read(target: &str) -> ::windows::core::Result<Option<Vec<u8>>> {
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        match unsafe { CredReadW(&HSTRING::from(target), CRED_TYPE_GENERIC, None, &mut found) } {
            Ok(()) => unsafe {
                let credential = &*found;
                let secret = if credential.CredentialBlob.is_null() {
                    Vec::new()
                } else {
                    std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize).to_vec()
                };
                CredFree(found as *const _);
                Ok(Some(secret))
            },
            Err(err) if err.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub fn delete(target: &str) -> ::windows::core::Result<()> {
        match unsafe { CredDeleteW(&HSTRING::from(target), CRED_TYPE_GENERIC, None) } {
            Err(err) if err.code() != ERROR_NOT_FOUND.to_hresult() => Err(err),
            _ => Ok(()),
        }
    }
}

fn broken(err: impl std::fmt::Display) -> Fault {
    log::error!("Windows Credential Manager: {err}");
    Fault::Storage
}

pub(super) fn save(target: &str, stored: &Stored) -> Result<(), Fault> {
    let secret = serde_json::to_vec(stored).map_err(broken)?;
    vault::write(target, &secret).map_err(broken)
}

pub(super) fn load(target: &str) -> Result<Option<Stored>, Fault> {
    let secret = vault::read(target).map_err(broken)?;
    Ok(secret.and_then(|raw| serde_json::from_slice(&raw).ok()))
}

pub(super) fn clear(target: &str) -> Result<(), Fault> {
    vault::delete(target).map_err(broken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_manager_round_trip() {
        let target = format!("Nota/test-{}", std::process::id());
        let stored = Stored { client_id: "c".repeat(32), refresh: "r".repeat(400), scope: "streaming".into(), user: "listener".into(), name: "Слухач".into() };
        save(&target, &stored).ok().unwrap();
        assert!(load(&target).ok().unwrap() == Some(stored));
        clear(&target).ok().unwrap();
        assert!(load(&target).ok().unwrap().is_none());
        clear(&target).ok().unwrap();
    }
}
