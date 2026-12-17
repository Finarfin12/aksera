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
