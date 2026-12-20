//! Browser storage for the wasm build. Desktop keeps its files.

#[cfg(target_family = "wasm")]
fn storage() -> Result<web_sys::Storage, String> {
    web_sys::window()
        .ok_or_else(|| "Browser window is unavailable".to_string())?
        .local_storage()
        .map_err(|error| format!("Local storage is unavailable: {error:?}"))?
        .ok_or_else(|| "Local storage is unavailable".to_string())
}

#[cfg(target_family = "wasm")]
pub fn read(key: &str) -> Result<Option<String>, String> {
    storage()?
        .get_item(key)
        .map_err(|error| format!("Failed to read {key}: {error:?}"))
}

#[cfg(target_family = "wasm")]
pub fn write(key: &str, value: &str) -> Result<(), String> {
    storage()?
        .set_item(key, value)
        .map_err(|error| format!("Failed to save {key}: {error:?}"))
}

#[cfg(target_family = "wasm")]
pub fn remove(key: &str) -> Result<(), String> {
    storage()?
        .remove_item(key)
        .map_err(|error| format!("Failed to remove {key}: {error:?}"))
}
