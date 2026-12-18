use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_path_for(path: &Path) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut os = path.as_os_str().to_os_string();
    os.push(format!(".{}.{}.darky-tmp", std::process::id(), seq));
    PathBuf::from(os)
}

fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    Ok(())
}

pub fn config_base() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .unwrap_or_else(|| PathBuf::from(".config"))
}

/// Where Darky stores its JSON config.
pub fn config_path() -> PathBuf {
    for key in ["DARKY_CONFIG", "DARKY_TERMINAL_CONFIG"] {
        if let Some(explicit) = std::env::var_os(key) {
            if !explicit.is_empty() {
                return PathBuf::from(explicit);
            }
        }
    }
    config_base().join("darky").join("config.json")
}

/// Pre-0.2 location, read-only migration fallback.
pub fn legacy_config_path() -> PathBuf {
    config_base().join("darky-terminal").join("config.json")
}

pub fn load_config_from(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn save_config_to(path: &Path, raw: &str) -> Result<(), String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| format!("invalid config JSON: {err}"))?;
    if !value.is_object() {
        return Err("config JSON must be an object".to_string());
    }
    let pretty = serde_json::to_string_pretty(&value)
        .map_err(|err| format!("could not format config JSON: {err}"))?;

    ensure_parent_dir(path)?;

    // One-time backup of whatever was there before Darky first rewrote it.
    if path.is_file() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.json");
        let backup = path.with_file_name(format!("{name}.darky-backup"));
        if !backup.exists() {
            let _ = fs::copy(path, &backup);
        }
    }

    let tmp = temp_path_for(path);
    {
        let mut file = fs::File::create(&tmp)
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
        file.write_all(pretty.as_bytes())
            .and_then(|_| file.write_all(b"\n"))
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
        file.sync_all()
            .map_err(|err| format!("could not flush {}: {err}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("could not replace {}: {err}", path.display())
    })
}

pub fn load_config() -> Option<String> {
    let path = config_path();
    if let Some(raw) = load_config_from(&path) {
        return Some(raw);
    }
    let has_explicit = ["DARKY_CONFIG", "DARKY_TERMINAL_CONFIG"]
        .iter()
        .any(|key| std::env::var_os(key).is_some_and(|value| !value.is_empty()));
    if has_explicit {
        None
    } else {
        load_config_from(&legacy_config_path())
    }
}

pub fn save_config(raw: &str) -> Result<(), String> {
    save_config_to(&config_path(), raw)
}

/// Session snapshot lives next to the config file.
pub fn session_path() -> PathBuf {
    config_path().with_file_name("session.json")
}

pub fn load_session_from(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn load_session() -> Option<String> {
    load_session_from(&session_path())
}

pub fn save_session_to(path: &Path, raw: &str) -> Result<(), String> {
    ensure_parent_dir(path)?;
    let tmp = temp_path_for(path);
    {
        let mut file = fs::File::create(&tmp)
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
        file.write_all(raw.as_bytes())
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
        file.sync_all()
            .map_err(|err| format!("could not flush {}: {err}", tmp.display()))?;
    }
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("could not replace {}: {err}", path.display())
    })
}

pub fn save_session(raw: &str) -> Result<(), String> {
    save_session_to(&session_path(), raw)
}

/// Remove the session snapshot so the next launch starts with a fresh tab.
pub fn remove_session() -> Result<(), String> {
    remove_session_at(&session_path())
}

pub fn remove_session_at(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("could not remove {}: {err}", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("darky-term-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("config.json")
    }

    #[test]
    fn saves_pretty_json_and_loads_it_back() {
        let path = temp_path("roundtrip");
        save_config_to(&path, r#"{"theme":"purple","opacity":0.88}"#).unwrap();
        let loaded = load_config_from(&path).unwrap();
        assert!(loaded.contains("\"theme\": \"purple\""));
        assert!(loaded.ends_with('\n'));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn rejects_invalid_or_non_object_json() {
        let path = temp_path("invalid");
        assert!(save_config_to(&path, "{not json").is_err());
        assert!(save_config_to(&path, "[1,2,3]").is_err());
        assert!(!path.exists());
    }

    #[test]
    fn session_roundtrips_atomically() {
        let path = temp_path("session");
        let dir = path.parent().unwrap().to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        let raw = r#"{"version":1,"tabs":[{"cwd":"/tmp"}]}"#;
        save_session_to(&path, raw).unwrap();
        assert_eq!(load_session_from(&path).as_deref(), Some(raw));
        let tmp = path.with_extension(format!("json.{}.darky-tmp", std::process::id()));
        assert!(!tmp.exists());
        save_session_to(&path, r#"{"version":1,"tabs":[]}"#).unwrap();
        assert_eq!(
            load_session_from(&path).as_deref(),
            Some(r#"{"version":1,"tabs":[]}"#)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_none() {
        let path = temp_path("missing");
        assert!(load_config_from(&path).is_none());
    }

    #[test]
    fn removing_a_session_is_idempotent() {
        let path = temp_path("remove-session");
        let dir = path.parent().unwrap().to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        save_session_to(&path, r#"{"version":2,"groups":[]}"#).unwrap();
        remove_session_at(&path).unwrap();
        assert!(!path.exists());
        remove_session_at(&path).unwrap();
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn config_saves_relative_filename() {
        let name = format!("darky-rel-{}.json", std::process::id());
        let path = Path::new(&name);
        let _ = fs::remove_file(path);
        save_config_to(path, r#"{"theme":"blue"}"#).unwrap();
        assert!(path.is_file());
        let _ = fs::remove_file(path);
        let _ = fs::remove_file(format!("{name}.darky-backup"));
    }
}
