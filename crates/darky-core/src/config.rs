use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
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

/// Atomically replace `path` with `bytes`, creating a fresh private temp file
/// (never following a pre-existing symlink) and fsyncing the parent directory.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    ensure_parent_dir(path)?;
    let mut attempts = 0;
    let tmp = loop {
        let candidate = temp_path_for(path);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&candidate)
        {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes).and_then(|_| file.sync_all()) {
                    let _ = fs::remove_file(&candidate);
                    return Err(format!("could not write {}: {err}", candidate.display()));
                }
                break candidate;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists && attempts < 16 => {
                attempts += 1;
            }
            Err(err) => {
                return Err(format!("could not write {}: {err}", candidate.display()));
            }
        }
    };
    fs::rename(&tmp, path).map_err(|err| {
        let _ = fs::remove_file(&tmp);
        format!("could not replace {}: {err}", path.display())
    })?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        if let Ok(dir) = fs::File::open(parent) {
            let _ = dir.sync_all();
        }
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

    // One-time backup of whatever was there before Darky first rewrote it.
    if path.is_file() {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("config.json");
        let backup = path.with_file_name(format!("{name}.darky-backup"));
        if fs::symlink_metadata(&backup).is_err() {
            if let Ok(raw) = fs::read(path) {
                if let Ok(mut file) = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&backup)
                {
                    let _ = file.write_all(&raw).and_then(|_| file.sync_all());
                }
            }
        }
    }

    let mut raw = pretty;
    raw.push('\n');
    write_atomic(path, raw.as_bytes())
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

/// Optional flat option-value, human-editable config next to `config.json`.
///
/// Lines are `option value` with `#` comments. When present its values are
/// applied on top of the JSON config, and the app rewrites it after settings
/// changes so the two files stay in sync.
pub fn conf_path() -> PathBuf {
    if let Some(explicit) = std::env::var_os("DARKY_CONF") {
        if !explicit.is_empty() {
            return PathBuf::from(explicit);
        }
    }
    config_path().with_file_name("darky.conf")
}

pub fn load_conf_from(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn load_conf() -> Option<String> {
    load_conf_from(&conf_path())
}

pub fn save_conf_to(path: &Path, raw: &str) -> Result<(), String> {
    write_atomic(path, raw.as_bytes())
}

pub fn save_conf(raw: &str) -> Result<(), String> {
    save_conf_to(&conf_path(), raw)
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
    fn missing_file_is_none() {
        let path = temp_path("missing");
        assert!(load_config_from(&path).is_none());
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
    #[test]
    fn conf_roundtrips_atomically() {
        let path = temp_path("conf");
        let dir = path.parent().unwrap().to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        let raw = "# Darky config\ntheme rose\nopacity 0.76\n";
        save_conf_to(&path, raw).unwrap();
        assert_eq!(load_conf_from(&path).as_deref(), Some(raw));
        assert!(path.is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod backup_tests {
    use super::*;

    #[test]
    fn backup_does_not_follow_preexisting_symlink() {
        let dir = std::env::temp_dir().join(format!("darky-config-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        fs::write(&path, r#"{"theme":"blue"}"#).unwrap();
        let victim = dir.join("victim.txt");
        fs::write(&victim, "keep me").unwrap();
        let backup = dir.join("config.json.darky-backup");
        std::os::unix::fs::symlink(&victim, &backup).unwrap();
        save_config_to(&path, r#"{"theme":"rose"}"#).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep me");
        assert!(fs::symlink_metadata(&backup)
            .unwrap()
            .file_type()
            .is_symlink());
        let _ = fs::remove_dir_all(&dir);
    }
}
