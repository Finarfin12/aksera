use keyring::Entry;

const SERVICE_PREFIX: &str = "Aksera/ai";

fn entry_for(provider_id: &str) -> Result<Entry, String> {
    let clean = provider_id.trim();
    if clean.is_empty() {
        return Err("Provider id is empty".to_string());
    }
    let target = format!("{SERVICE_PREFIX}/{clean}");
    Entry::new(&target, "api_key").map_err(|e| format!("Credential store init failed: {e}"))
}

pub fn save_api_key(provider_id: &str, api_key: &str) -> Result<(), String> {
    let entry = entry_for(provider_id)?;
    entry
        .set_password(api_key)
        .map_err(|e| format!("Failed to save key in Credential Manager: {e}"))
}

pub fn load_api_key(provider_id: &str) -> Result<Option<String>, String> {
    let entry = entry_for(provider_id)?;
    match entry.get_password() {
        Ok(pw) if pw.is_empty() => Ok(None),
        Ok(pw) => Ok(Some(pw)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(format!("Failed to read key from Credential Manager: {e}")),
    }
}

pub fn has_api_key(provider_id: &str) -> bool {
    load_api_key(provider_id).ok().flatten().is_some()
}

pub fn delete_api_key(provider_id: &str) -> Result<(), String> {
    let entry = entry_for(provider_id)?;
    match entry.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(format!("Failed to delete key from Credential Manager: {e}")),
    }
}

pub fn delete_all_aksera_keys(extra_provider_ids: &[String]) {
    for id in extra_provider_ids {
        let _ = delete_api_key(id);
    }
    #[cfg(windows)]
    {
        win_cred_cleanup::delete_prefixed("Aksera/ai/");
    }
}

#[cfg(windows)]
mod win_cred_cleanup {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[repr(C)]
    struct CredentialW {
        flags: u32,
        cred_type: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: u64,
        credential_blob_size: u32,
        credential_blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut std::ffi::c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }

    const CRED_TYPE_GENERIC: u32 = 1;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn CredEnumerateW(
            filter: *const u16,
            flags: u32,
            count: *mut u32,
            credentials: *mut *mut *mut CredentialW,
        ) -> i32;
        fn CredDeleteW(target_name: *const u16, cred_type: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut std::ffi::c_void);
    }

    pub fn delete_prefixed(prefix: &str) {
        let filter: Vec<u16> = OsStr::new(&format!("{prefix}*"))
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut count: u32 = 0;
        let mut creds: *mut *mut CredentialW = ptr::null_mut();
        let ok = unsafe { CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut creds) };
        if ok == 0 || creds.is_null() {
            return;
        }
        unsafe {
            let slice = std::slice::from_raw_parts(creds, count as usize);
            for &cred in slice {
                if !cred.is_null() && !(*cred).target_name.is_null() {
                    let _ = CredDeleteW((*cred).target_name, CRED_TYPE_GENERIC, 0);
                }
            }
            CredFree(creds as *mut std::ffi::c_void);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t109_keyring_roundtrip_and_delete() {
        let id = "zztest-aksera-provider-109";
        let secret = "zztest-secret-value-not-real";
        save_api_key(id, secret).expect("save key");
        assert_eq!(load_api_key(id).expect("load key").as_deref(), Some(secret));
        assert!(has_api_key(id));
        delete_api_key(id).expect("delete key");
        assert_eq!(load_api_key(id).expect("load deleted"), None);
        assert!(!has_api_key(id));
    }
}
