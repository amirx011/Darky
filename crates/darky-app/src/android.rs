//! Android entry point and platform glue.
//!
//! The Android build is a `cdylib` loaded by `android.app.NativeActivity`
//! through `android-activity`. In addition to the shared event loop and
//! renderer this module boots a bundled Termux userland (extracted from APK
//! assets at first launch), exposes it through proot, implements the Termux
//! `am` socket protocol for app-level intents, and provides Android-specific
//! storage, clipboard and lifecycle integration.

use crate::{App, ControlFlow, EventLoop};
use jni::objects::{Global, JObject, JString, JValue};
use jni::vm::JavaVM;
use jni::{jni_sig, jni_str};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;
use std::thread;
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid;

static APP: RwLock<Option<AndroidApp>> = RwLock::new(None);
static TERMUX_PATHS: RwLock<Option<TermuxPaths>> = RwLock::new(None);
static WAKE_LOCK: RwLock<Option<Global<JObject<'static>>>> = RwLock::new(None);
static STORAGE_ACCESS_REQUESTED: AtomicBool = AtomicBool::new(false);
const TERMUX_AM_SOCKET_DIR: &str = "com.termux/termux-am";
const TERMUX_AM_SOCKET_FILE: &str = "am.sock";

#[derive(Clone, Debug)]
struct TermuxPaths {
    base: PathBuf,
    host_prefix: PathBuf,
    host_home: PathBuf,
    rootfs: PathBuf,
    staging: PathBuf,
    launch_wrapper: PathBuf,
    ready_marker: PathBuf,
    fail_marker: PathBuf,
    version_marker: PathBuf,
    am_socket: PathBuf,
}

fn termux_abi() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    {
        "aarch64"
    }
    #[cfg(target_arch = "x86_64")]
    {
        "x86_64"
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        "unsupported"
    }
}

/// Run `f` on an attached JNI thread with the current Activity object.
fn with_activity<R>(
    f: impl FnOnce(&mut jni::Env<'_>, &JObject<'_>) -> jni::errors::Result<R>,
) -> Option<R> {
    with_activity_checked(f).and_then(Result::ok)
}

fn with_activity_checked<R>(
    f: impl FnOnce(&mut jni::Env<'_>, &JObject<'_>) -> jni::errors::Result<R>,
) -> Option<jni::errors::Result<R>> {
    let guard = APP.read().ok()?;
    let app = guard.as_ref()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
    let result = vm.attach_current_thread(|env| -> jni::errors::Result<R> {
        // SAFETY: android-activity guarantees the Activity reference is valid
        // for the lifetime of the AndroidApp and until MainEvent::Destroy.
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr)? };
        f(env, activity.as_ref())
    });
    Some(result)
}

fn java_string(env: &mut jni::Env<'_>, object: &JObject<'_>) -> jni::errors::Result<String> {
    let raw = object.as_raw();
    let jstr = unsafe { env.as_cast_raw::<JString>(&raw)? };
    jstr.try_to_string(env)
}

fn android_sdk_int() -> i32 {
    with_activity(|env, _| {
        let class = env.find_class(jni_str!("android/os/Build$VERSION"))?;
        let value = env.get_static_field(&class, jni_str!("SDK_INT"), jni_sig!(jint))?;
        value.i()
    })
    .unwrap_or(26)
}

fn android_locale() -> Option<String> {
    with_activity(|env, _| {
        let locale_class = env.find_class(jni_str!("java/util/Locale"))?;
        let locale = env
            .call_static_method(
                &locale_class,
                jni_str!("getDefault"),
                jni_sig!(() -> java.util.Locale),
                &[],
            )?
            .l()?;
        let text = env
            .call_method(
                &locale,
                jni_str!("toString"),
                jni_sig!(() -> java.lang.String),
                &[],
            )?
            .l()?;
        java_string(env, &text)
    })
    .filter(|value| !value.trim().is_empty())
}

/// Show the soft keyboard even if winit already believes IME is enabled
/// (e.g. Android hid it with the system Back gesture).
pub fn show_soft_keyboard() {
    if let Ok(guard) = APP.read() {
        if let Some(app) = guard.as_ref() {
            app.show_soft_input(true);
        }
    }
}

pub fn hide_soft_keyboard() {
    if let Ok(guard) = APP.read() {
        if let Some(app) = guard.as_ref() {
            app.hide_soft_input(false);
        }
    }
}

/// Send the task to the background instead of finishing the Activity.
///
/// winit's Android backend only allows one EventLoop per process, while
/// finishing the Activity can leave the process cached and call `android_main`
/// again on relaunch. Keeping the Activity alive preserves the terminal session
/// and avoids that recreation.
pub fn move_task_to_back() {
    let result = with_activity(|env, activity| {
        env.call_method(
            activity,
            jni_str!("moveTaskToBack"),
            jni_sig!((jboolean) -> jboolean),
            &[JValue::Bool(true)],
        )?;
        Ok(())
    });
    if result.is_none() {
        log::warn!("could not move Android task to back");
    }
}

fn clipboard_manager<'local>(
    env: &mut jni::Env<'local>,
    activity: &JObject<'_>,
) -> jni::errors::Result<JObject<'local>> {
    let service = env.new_string("clipboard")?;
    let manager = env
        .call_method(
            activity,
            jni_str!("getSystemService"),
            jni_sig!((java.lang.String) -> java.lang.Object),
            &[JValue::Object(service.as_ref())],
        )?
        .l()?;
    Ok(manager)
}

pub fn clipboard_store(text: &str) -> bool {
    let result = with_activity_checked(|env, activity| {
        let manager = clipboard_manager(env, activity)?;
        let label = env.new_string("Darky")?;
        let value = env.new_string(text)?;
        let clip_class = env.find_class(jni_str!("android/content/ClipData"))?;
        let clip = env
            .call_static_method(
                &clip_class,
                jni_str!("newPlainText"),
                jni_sig!((java.lang.CharSequence, java.lang.CharSequence) -> android.content.ClipData),
                &[JValue::Object(label.as_ref()), JValue::Object(value.as_ref())],
            )?
            .l()?;
        env.call_method(
            &manager,
            jni_str!("setPrimaryClip"),
            jni_sig!((android.content.ClipData) -> void),
            &[JValue::Object(clip.as_ref())],
        )?;
        Ok(())
    });
    match result {
        Some(Ok(())) => true,
        Some(Err(err)) => {
            log::warn!("could not write Android clipboard: {err:?}");
            false
        }
        None => {
            log::warn!("could not write Android clipboard: Activity unavailable");
            false
        }
    }
}

pub fn clipboard_load() -> Option<String> {
    let result = with_activity(|env, activity| {
        let manager = clipboard_manager(env, activity)?;
        let clip = env
            .call_method(
                &manager,
                jni_str!("getPrimaryClip"),
                jni_sig!(() -> android.content.ClipData),
                &[],
            )?
            .l()?;
        if clip.is_null() {
            return Ok(None);
        }
        let count = env
            .call_method(&clip, jni_str!("getItemCount"), jni_sig!(() -> jint), &[])?
            .i()?;
        if count <= 0 {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                jni_str!("getItemAt"),
                jni_sig!((jint) -> "android.content.ClipData$Item"),
                &[JValue::Int(0)],
            )?
            .l()?;
        if item.is_null() {
            return Ok(None);
        }
        let text = env
            .call_method(
                &item,
                jni_str!("getText"),
                jni_sig!(() -> java.lang.CharSequence),
                &[],
            )?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let string_obj = env
            .call_method(
                &text,
                jni_str!("toString"),
                jni_sig!(() -> java.lang.String),
                &[],
            )?
            .l()?;
        Ok(Some(java_string(env, &string_obj)?))
    });
    if result.is_none() {
        log::warn!("could not read Android clipboard");
    }
    result.flatten()
}

/// Open a URL in another Android app via `Intent.ACTION_VIEW`.
pub fn open_url(url: &str) {
    let Some(app) = APP.read().ok().and_then(|guard| guard.clone()) else {
        log::warn!("could not open URL {url}: Activity unavailable");
        return;
    };
    let url = url.to_string();
    app.run_on_java_main_thread(Box::new(move || {
        let result = with_activity_checked(|env, activity| {
            let action = env.new_string("android.intent.action.VIEW")?;
            let intent_class = env.find_class(jni_str!("android/content/Intent"))?;
            let intent = env.new_object(
                &intent_class,
                jni_sig!((java.lang.String) -> void),
                &[JValue::Object(action.as_ref())],
            )?;
            let uri_class = env.find_class(jni_str!("android/net/Uri"))?;
            let url_obj = env.new_string(&url)?;
            let uri = env
                .call_static_method(
                    &uri_class,
                    jni_str!("parse"),
                    jni_sig!((java.lang.String) -> android.net.Uri),
                    &[JValue::Object(url_obj.as_ref())],
                )?
                .l()?;
            env.call_method(
                &intent,
                jni_str!("setData"),
                jni_sig!((android.net.Uri) -> android.content.Intent),
                &[JValue::Object(uri.as_ref())],
            )?;
            let mut flags = 0x1000_0000;
            if url.starts_with("content://") {
                flags |= 0x1;
            }
            env.call_method(
                &intent,
                jni_str!("addFlags"),
                jni_sig!((jint) -> android.content.Intent),
                &[JValue::Int(flags)],
            )?;
            env.call_method(
                activity,
                jni_str!("startActivity"),
                jni_sig!((android.content.Intent) -> void),
                &[JValue::Object(intent.as_ref())],
            )?;
            Ok(())
        });
        match result {
            Some(Ok(())) => {}
            Some(Err(err)) => log::warn!("could not open URL {url}: {err:?}"),
            None => log::warn!("could not open URL {url}: Activity unavailable"),
        }
    }));
}

/// Current Android content rectangle (screen coordinates minus system bars/IME).
pub fn content_rect() -> Option<(i32, i32, i32, i32)> {
    let guard = APP.read().ok()?;
    let app = guard.as_ref()?;
    let rect = app.content_rect();
    Some((rect.left, rect.top, rect.right, rect.bottom))
}

/// Space occupied by system bars around the full-screen surface, in physical
/// pixels, as (left, top, right, bottom).
pub fn content_insets(width: u32, height: u32) -> Option<(f32, f32, f32, f32)> {
    let (left, top, right, bottom) = content_rect()?;
    let left = left.clamp(0, width as i32) as f32;
    let top = top.clamp(0, height as i32) as f32;
    let right = (width as i32 - right).clamp(0, width as i32) as f32;
    let bottom = (height as i32 - bottom).clamp(0, height as i32) as f32;
    Some((left, top, right, bottom))
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"))
}

fn write_launch_wrapper(paths: &TermuxPaths) -> Result<(), String> {
    let script = format!(
        "#!/system/bin/sh\nREADY={}\nFAIL={}\nwhile [ ! -f \"$READY\" ]; do\n  if [ -f \"$FAIL\" ]; then\n    printf 'Darky Termux setup failed:\\n' >&2\n    cat \"$FAIL\" >&2\n    exit 1\n  fi\n  sleep 1\ndone\nexec \"$@\"\n",
        shell_quote(&paths.ready_marker),
        shell_quote(&paths.fail_marker),
    );
    fs::write(&paths.launch_wrapper, script)
        .map_err(|err| format!("could not write Termux launcher: {err}"))?;
    fs::set_permissions(&paths.launch_wrapper, fs::Permissions::from_mode(0o700))
        .map_err(|err| format!("could not chmod Termux launcher: {err}"))?;
    Ok(())
}

fn prepare_rootfs_dirs(paths: &TermuxPaths) -> Result<(), String> {
    for rel in [
        "data/data/com.termux/files/usr",
        "data/data/com.termux/files/home",
        "data/data/com.termux/files/apps",
        "data/data/com.termux/cache",
        "data/data/dev.darky.darky",
        "data/user/0/dev.darky.darky",
        "dev",
        "proc",
        "sys",
        "system",
        "apex",
        "vendor",
        "product",
        "system_ext",
        "odm",
        "storage",
        "sdcard",
        "mnt",
        "tmp",
        "linkerconfig/com.android.art",
        "etc",
    ] {
        fs::create_dir_all(paths.rootfs.join(rel))
            .map_err(|err| format!("could not create rootfs directory {rel}: {err}"))?;
    }
    for rel in [
        "linkerconfig/ld.config.txt",
        "linkerconfig/com.android.art/ld.config.txt",
        "property_contexts",
    ] {
        let file = paths.rootfs.join(rel);
        if !file.exists() {
            let _ = File::create(&file);
        }
    }
    Ok(())
}

fn prepare_environment(app: &AndroidApp) -> TermuxPaths {
    let base = app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp/darky"));
    let data = base
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp"));
    let host_home = base.join("home");
    let host_config = base.join("config");
    let host_tmp = base.join("tmp");
    let host_prefix = base.join("usr");
    let host_apps = base.join("apps");
    let host_cache = data.join("cache");
    let rootfs = data.join("termux-rootfs");
    let staging = base.join("usr-staging");
    let launch_wrapper = base.join(".darky-termux-launch");
    let ready_marker = base.join(".termux-ready");
    let fail_marker = base.join(".termux-fail");
    let version_marker = host_prefix.join("etc/termux/darky-bootstrap-version");
    let am_socket = host_apps
        .join(TERMUX_AM_SOCKET_DIR)
        .join(TERMUX_AM_SOCKET_FILE);

    for dir in [
        &base,
        &host_home,
        &host_config,
        &host_tmp,
        &host_apps,
        &host_cache,
        &rootfs,
    ] {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::set_permissions(&host_home, fs::Permissions::from_mode(0o700));
    let _ = fs::set_permissions(&host_tmp, fs::Permissions::from_mode(0o700));
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));

    let paths = TermuxPaths {
        base: base.clone(),
        host_prefix: host_prefix.clone(),
        host_home: host_home.clone(),
        rootfs: rootfs.clone(),
        staging,
        launch_wrapper: launch_wrapper.clone(),
        ready_marker,
        fail_marker,
        version_marker,
        am_socket,
    };
    if let Err(err) = prepare_rootfs_dirs(&paths) {
        log::error!("{err}");
    }
    if let Err(err) = write_launch_wrapper(&paths) {
        log::error!("{err}");
    }
    let _ = fs::remove_file(&paths.ready_marker);
    let _ = fs::remove_file(&paths.fail_marker);

    let sdk_int = android_sdk_int();
    let locale = android_locale().unwrap_or_else(|| "en_US".to_string());
    let lang = if locale.contains('.') {
        locale
    } else {
        format!("{}.UTF-8", locale.replace('-', "_"))
    };

    let set = |key: &str, value: std::ffi::OsString| {
        // Called once on the Android main thread before any threads start.
        std::env::set_var(key, value);
    };
    set("HOME", host_home.clone().into_os_string());
    set("XDG_CONFIG_HOME", host_config.clone().into_os_string());
    set("TMPDIR", host_tmp.clone().into_os_string());
    set("SHELL", "/system/bin/sh".into());
    set(
        "PATH",
        "/system/bin:/system/xbin:/product/bin:/apex/com.android.runtime/bin".into(),
    );
    set("TERM", "xterm-256color".into());
    set("LANG", lang.into());
    set("DARKY_ANDROID", "1".into());
    set("DARKY_TERMUX", "1".into());
    set("DARKY_TERMUX_PREFIX", host_prefix.clone().into_os_string());
    set("DARKY_TERMUX_HOME", host_home.clone().into_os_string());
    set("DARKY_TERMUX_FILES", base.clone().into_os_string());
    set("DARKY_TERMUX_APPS", host_apps.clone().into_os_string());
    set("DARKY_TERMUX_CACHE", host_cache.clone().into_os_string());
    set("DARKY_ANDROID_DATA", data.clone().into_os_string());
    set("DARKY_TERMUX_ROOTFS", rootfs.clone().into_os_string());
    set("DARKY_TERMUX_TMP", host_tmp.clone().into_os_string());
    set(
        "DARKY_TERMUX_LAUNCH",
        launch_wrapper.clone().into_os_string(),
    );
    set("DARKY_ANDROID_SDK_INT", sdk_int.to_string().into());

    if let Ok(mut slot) = TERMUX_PATHS.write() {
        *slot = Some(paths.clone());
    }
    if let Err(err) = setup_storage_symlinks_for(&paths) {
        log::warn!("could not prepare ~/storage links: {err}");
    }
    paths
}

fn open_asset_bytes(
    manager: &ndk::asset::AssetManager,
    name: &str,
    dest: &Path,
) -> Result<(), String> {
    let cname = CString::new(name).map_err(|_| format!("invalid asset name: {name}"))?;
    let mut asset = manager
        .open(&cname)
        .ok_or_else(|| format!("missing APK asset: {name}"))?;
    let mut file =
        File::create(dest).map_err(|err| format!("could not create {}: {err}", dest.display()))?;
    std::io::copy(&mut asset, &mut file)
        .map_err(|err| format!("could not copy asset {name}: {err}"))?;
    file.flush()
        .map_err(|err| format!("could not flush {}: {err}", dest.display()))?;
    Ok(())
}

fn read_asset_string(manager: &ndk::asset::AssetManager, name: &str) -> Result<String, String> {
    let cname = CString::new(name).map_err(|_| format!("invalid asset name: {name}"))?;
    let mut asset = manager
        .open(&cname)
        .ok_or_else(|| format!("missing APK asset: {name}"))?;
    let mut text = String::new();
    asset
        .read_to_string(&mut text)
        .map_err(|err| format!("could not read asset {name}: {err}"))?;
    Ok(text)
}

fn encode_mode(mode: u32) -> fs::Permissions {
    let executable = mode & 0o111 != 0;
    fs::Permissions::from_mode(if executable { 0o700 } else { 0o600 })
}

fn safe_relative(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for component in Path::new(name).components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            Component::RootDir | Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

fn extract_zip(
    archive_path: &Path,
    dest: &Path,
    collect_symlinks: bool,
) -> Result<Vec<(String, String)>, String> {
    let file = File::open(archive_path)
        .map_err(|err| format!("could not open {}: {err}", archive_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| format!("invalid zip {}: {err}", archive_path.display()))?;
    let mut symlinks = Vec::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|err| format!("corrupt zip entry in {}: {err}", archive_path.display()))?;
        let raw_name = entry
            .name()
            .map_err(|err| format!("invalid zip entry name: {err}"))?
            .into_owned();
        let clean_name = raw_name.trim_start_matches("./").to_string();
        if collect_symlinks && clean_name == "SYMLINKS.txt" {
            let mut text = String::new();
            entry
                .read_to_string(&mut text)
                .map_err(|err| format!("could not read SYMLINKS.txt: {err}"))?;
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                let parts: Vec<&str> = line.split('←').collect();
                if parts.len() != 2 || parts[0].is_empty() || parts[1].is_empty() {
                    return Err(format!("malformed SYMLINKS.txt line: {line}"));
                }
                symlinks.push((parts[0].to_string(), parts[1].to_string()));
            }
            continue;
        }
        let Some(relative) = safe_relative(&clean_name) else {
            return Err(format!(
                "unsafe path in {}: {raw_name}",
                archive_path.display()
            ));
        };
        let target = dest.join(&relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)
                .map_err(|err| format!("could not create {}: {err}", target.display()))?;
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o700));
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
        }
        let mode = entry.unix_mode().unwrap_or(0o600);
        if mode & 0o170000 == 0o120000 {
            let mut link_target = Vec::new();
            entry
                .read_to_end(&mut link_target)
                .map_err(|err| format!("could not read symlink {}: {err}", target.display()))?;
            let link_target = std::ffi::OsString::from_vec(link_target);
            let _ = fs::remove_file(&target);
            let _ = fs::remove_dir_all(&target);
            symlink(&link_target, &target)
                .map_err(|err| format!("could not create symlink {}: {err}", target.display()))?;
            continue;
        }
        {
            let mut out = File::create(&target)
                .map_err(|err| format!("could not create {}: {err}", target.display()))?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|err| format!("could not extract {}: {err}", target.display()))?;
        }
        let executable = mode & 0o111 != 0
            || clean_name.starts_with("bin/")
            || clean_name.starts_with("libexec/")
            || clean_name.starts_with("lib/apt/apt-helper")
            || clean_name.starts_with("lib/apt/methods");
        let permissions = if executable {
            fs::Permissions::from_mode(0o700)
        } else {
            encode_mode(mode)
        };
        fs::set_permissions(&target, permissions)
            .map_err(|err| format!("could not chmod {}: {err}", target.display()))?;
    }
    Ok(symlinks)
}

fn apply_symlinks(dest: &Path, symlinks: &[(String, String)]) -> Result<(), String> {
    for (target, link) in symlinks {
        let Some(relative) = safe_relative(link) else {
            return Err(format!("unsafe symlink path: {link}"));
        };
        let path = dest.join(&relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
        }
        let _ = fs::remove_file(&path);
        symlink(target, &path)
            .map_err(|err| format!("could not create symlink {}: {err}", path.display()))?;
    }
    Ok(())
}

fn write_guest_script(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    fs::write(path, content).map_err(|err| format!("could not write {}: {err}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
        .map_err(|err| format!("could not chmod {}: {err}", path.display()))
}

fn apply_runtime_overrides(staging: &Path) -> Result<(), String> {
    // Bootstrap's `am` is an app_process wrapper for com.termux. Route all
    // `am` invocations through termux-am/termux-am-socket so our Rust app
    // command server handles them.
    write_guest_script(
        &staging.join("bin/am"),
        "#!/data/data/com.termux/files/usr/bin/bash\nexec /data/data/com.termux/files/usr/bin/termux-am \"$@\"\n",
    )?;
    write_guest_script(
        &staging.join("bin/termux-clipboard-get"),
        "#!/data/data/com.termux/files/usr/bin/sh\nexec /data/data/com.termux/files/usr/bin/am darky-clipboard-get\n",
    )?;
    write_guest_script(
        &staging.join("bin/termux-clipboard-set"),
        "#!/data/data/com.termux/files/usr/bin/sh\nif [ \"$#\" -gt 0 ]; then\n  TEXT=\"$*\"\nelse\n  TEXT=\"$(cat)\"\nfi\nexec /data/data/com.termux/files/usr/bin/am darky-clipboard-set \"$TEXT\"\n",
    )?;

    let lib = staging.join("lib");
    for link in ["libtalloc.so.2", "libtalloc.so"] {
        let path = lib.join(link);
        let _ = fs::remove_file(&path);
        symlink("libtalloc.so.2.5.0", &path)
            .map_err(|err| format!("could not create {}: {err}", path.display()))?;
    }
    // Report the working directory through OSC 7 for bash/zsh profile
    // shells and fish. proot keeps the traced shell's kernel cwd at the
    // launch directory, so /proc polling cannot track guest `cd`; this is
    // the standard terminal shell-integration channel Darky already parses.
    let profile_dir = staging.join("etc/profile.d");
    fs::create_dir_all(&profile_dir)
        .map_err(|err| format!("could not create {}: {err}", profile_dir.display()))?;
    write_guest_script(
        &profile_dir.join("00-darky-osc7.sh"),
        r#"# Darky: report the guest working directory via OSC 7.
__darky_osc7() {
  printf '\033]7;file://%s\033\\' "$PWD"
}
if [ -n "${BASH_VERSION-}" ]; then
  case ";${PROMPT_COMMAND-};" in
    *";__darky_osc7;"*) ;;
    *) PROMPT_COMMAND="__darky_osc7${PROMPT_COMMAND:+;$PROMPT_COMMAND}" ;;
  esac
elif [ -n "${ZSH_VERSION-}" ]; then
  autoload -Uz add-zsh-hook 2>/dev/null && add-zsh-hook precmd __darky_osc7
fi
"#,
    )?;
    let fish_conf = staging.join("etc/fish/conf.d");
    fs::create_dir_all(&fish_conf)
        .map_err(|err| format!("could not create {}: {err}", fish_conf.display()))?;
    write_guest_script(
        &fish_conf.join("darky-osc7.fish"),
        r#"# Darky: report the guest working directory via OSC 7.
function __darky_osc7 --on-event fish_prompt
    printf '\e]7;file://%s\e\\' $PWD
end
"#,
    )?;
    let version_dir = staging.join("etc/termux");
    fs::create_dir_all(&version_dir)
        .map_err(|err| format!("could not create {}: {err}", version_dir.display()))?;
    Ok(())
}

fn mark_fail(paths: &TermuxPaths, message: &str) {
    let _ = fs::write(&paths.fail_marker, format!("{message}\n"));
    log::error!("Termux bootstrap failed: {message}");
}

fn extract_termux_assets(
    manager: &ndk::asset::AssetManager,
    paths: &TermuxPaths,
) -> Result<(), String> {
    let abi = termux_abi();
    if abi == "unsupported" {
        return Err("this Android ABI is not supported by the bundled Termux userland".to_string());
    }
    let version = read_asset_string(manager, &format!("termux/{abi}/version"))?;
    let version = version.trim().to_string();
    let current = fs::read_to_string(&paths.version_marker)
        .ok()
        .map(|value| value.trim().to_string());
    let complete = paths.host_prefix.join("bin/login").is_file()
        && paths.host_prefix.join("bin/proot").is_file()
        && paths.host_prefix.join("bin/am").is_file();
    if current.as_deref() == Some(version.as_str()) && complete {
        let _ = fs::write(&paths.ready_marker, "ready\n");
        return Ok(());
    }

    log::info!("extracting Termux userland for {abi}");
    let _ = fs::remove_dir_all(&paths.staging);
    fs::create_dir_all(&paths.staging)
        .map_err(|err| format!("could not create staging directory: {err}"))?;
    let bootstrap_tmp = paths.base.join(".darky-bootstrap.zip");
    let runtime_tmp = paths.base.join(".darky-runtime.zip");
    let cleanup = |paths: &TermuxPaths, bootstrap: &Path, runtime: &Path| {
        let _ = fs::remove_file(bootstrap);
        let _ = fs::remove_file(runtime);
        let _ = fs::remove_dir_all(&paths.staging);
    };
    let result = (|| -> Result<(), String> {
        open_asset_bytes(
            manager,
            &format!("termux/{abi}/bootstrap.zip"),
            &bootstrap_tmp,
        )?;
        let symlinks = extract_zip(&bootstrap_tmp, &paths.staging, true)?;
        if symlinks.is_empty() {
            return Err("bootstrap archive has no SYMLINKS.txt".to_string());
        }
        apply_symlinks(&paths.staging, &symlinks)?;
        open_asset_bytes(manager, &format!("termux/{abi}/runtime.zip"), &runtime_tmp)?;
        extract_zip(&runtime_tmp, &paths.staging, false)?;
        apply_symlinks(
            &paths.staging,
            &[
                (
                    "libtalloc.so.2.5.0".to_string(),
                    "lib/libtalloc.so.2".to_string(),
                ),
                (
                    "libtalloc.so.2.5.0".to_string(),
                    "lib/libtalloc.so".to_string(),
                ),
            ],
        )?;
        apply_runtime_overrides(&paths.staging)?;
        let version_file = paths.staging.join("etc/termux/darky-bootstrap-version");
        fs::write(&version_file, format!("{version}\n"))
            .map_err(|err| format!("could not write version marker: {err}"))?;
        let _ = fs::set_permissions(&version_file, fs::Permissions::from_mode(0o600));

        let old = paths.base.join("usr-old");
        let _ = fs::remove_dir_all(&old);
        if paths.host_prefix.exists() {
            fs::rename(&paths.host_prefix, &old)
                .map_err(|err| format!("could not move old prefix aside: {err}"))?;
        }
        if let Err(err) = fs::rename(&paths.staging, &paths.host_prefix) {
            if old.exists() && !paths.host_prefix.exists() {
                let _ = fs::rename(&old, &paths.host_prefix);
            }
            return Err(format!("could not install extracted prefix: {err}"));
        }
        let _ = fs::remove_dir_all(&old);
        Ok(())
    })();
    cleanup(paths, &bootstrap_tmp, &runtime_tmp);
    result?;
    fs::write(&paths.ready_marker, "ready\n")
        .map_err(|err| format!("could not write ready marker: {err}"))?;
    Ok(())
}

fn start_termux_bootstrap(app: &AndroidApp, paths: TermuxPaths) {
    let manager = app.asset_manager();
    let fail_paths = paths.clone();
    let spawn = thread::Builder::new()
        .name("darky-termux-bootstrap".into())
        .spawn(move || {
            if let Err(err) = extract_termux_assets(&manager, &paths) {
                mark_fail(&paths, &err);
            }
        });
    if let Err(err) = spawn {
        mark_fail(
            &fail_paths,
            &format!("could not start Termux bootstrap thread: {err}"),
        );
    }
}

fn java_file_path(
    env: &mut jni::Env<'_>,
    file: &JObject<'_>,
) -> jni::errors::Result<Option<PathBuf>> {
    if file.is_null() {
        return Ok(None);
    }
    let path = env
        .call_method(
            file,
            jni_str!("getAbsolutePath"),
            jni_sig!("()Ljava/lang/String;"),
            &[],
        )?
        .l()?;
    if path.is_null() {
        return Ok(None);
    }
    let text = java_string(env, &path)?;
    let text = text.trim();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(text)))
    }
}

fn android_external_storage_root() -> Option<PathBuf> {
    let result = with_activity(|env, _| {
        let env_class = env.find_class(jni_str!("android/os/Environment"))?;
        let file = env
            .call_static_method(
                &env_class,
                jni_str!("getExternalStorageDirectory"),
                jni_sig!("()Ljava/io/File;"),
                &[],
            )?
            .l()?;
        java_file_path(env, &file)
    });
    result.flatten()
}

fn android_external_files_dir() -> Option<PathBuf> {
    let result = with_activity(|env, activity| {
        let null = JObject::null();
        let file = env
            .call_method(
                activity,
                jni_str!("getExternalFilesDir"),
                jni_sig!("(Ljava/lang/String;)Ljava/io/File;"),
                &[JValue::Object(&null)],
            )?
            .l()?;
        java_file_path(env, &file)
    });
    result.flatten()
}

fn request_runtime_storage_permission() {
    let app = APP.read().ok().and_then(|guard| guard.clone());
    let Some(app) = app else {
        return;
    };
    app.run_on_java_main_thread(Box::new(move || {
        let result = with_activity_checked(|env, activity| {
            let mut missing = Vec::new();
            for name in [
                "android.permission.READ_EXTERNAL_STORAGE",
                "android.permission.WRITE_EXTERNAL_STORAGE",
            ] {
                let permission = env.new_string(name)?;
                let granted = env
                    .call_method(
                        activity,
                        jni_str!("checkSelfPermission"),
                        jni_sig!((java.lang.String) -> jint),
                        &[JValue::Object(permission.as_ref())],
                    )?
                    .i()?;
                if granted != 0 {
                    missing.push(permission);
                }
            }
            if missing.is_empty() {
                return Ok(());
            }
            let string_class = env.find_class(jni_str!("java/lang/String"))?;
            let empty = env.new_string("")?;
            let array = env.new_object_array(missing.len() as i32, &string_class, &empty)?;
            for (index, permission) in missing.iter().enumerate() {
                let _ = array.set_element(env, index, permission);
            }
            env.call_method(
                activity,
                jni_str!("requestPermissions"),
                jni_sig!(([java.lang.String], jint) -> void),
                &[JValue::Object(array.as_ref()), JValue::Int(7)],
            )?;
            Ok(())
        });
        if let Some(Err(err)) = result {
            log::warn!("could not request storage permission: {err:?}");
        }
    }));
}

/// Ask once per process for shared-storage access so Android's own files
/// (for example `/sdcard/Download`) are usable like on a desktop shell.
pub fn ensure_storage_access() {
    if STORAGE_ACCESS_REQUESTED.swap(true, Ordering::SeqCst) {
        return;
    }
    request_runtime_storage_permission();
}

fn request_storage_permission() {
    let app = APP.read().ok().and_then(|guard| guard.clone());
    let Some(app) = app else {
        return;
    };
    let sdk = android_sdk_int();
    if sdk < 30 {
        request_runtime_storage_permission();
        return;
    }
    app.run_on_java_main_thread(Box::new(move || {
        let result = with_activity_checked(|env, activity| {
            let env_class = env.find_class(jni_str!("android/os/Environment"))?;
            let manager = env
                .call_static_method(
                    &env_class,
                    jni_str!("isExternalStorageManager"),
                    jni_sig!("()Z"),
                    &[],
                )?
                .z()?;
            if manager {
                return Ok(());
            }
            let uri_class = env.find_class(jni_str!("android/net/Uri"))?;
            let package = env.new_string("package:dev.darky.darky")?;
            let uri = env
                .call_static_method(
                    &uri_class,
                    jni_str!("parse"),
                    jni_sig!((java.lang.String) -> android.net.Uri),
                    &[JValue::Object(package.as_ref())],
                )?
                .l()?;
            let action =
                env.new_string("android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION")?;
            let intent_class = env.find_class(jni_str!("android/content/Intent"))?;
            let intent = env.new_object(
                &intent_class,
                jni_sig!((java.lang.String) -> void),
                &[JValue::Object(action.as_ref())],
            )?;
            env.call_method(
                &intent,
                jni_str!("setData"),
                jni_sig!((android.net.Uri) -> android.content.Intent),
                &[JValue::Object(uri.as_ref())],
            )?;
            env.call_method(
                activity,
                jni_str!("startActivity"),
                jni_sig!((android.content.Intent) -> void),
                &[JValue::Object(intent.as_ref())],
            )?;
            Ok(())
        });
        if let Some(Err(err)) = result {
            log::warn!("could not request storage permission: {err:?}");
        }
    }));
}

fn set_wake_lock(enable: bool) {
    let result = with_activity_checked(|env, activity| {
        if enable {
            if WAKE_LOCK.read().ok().is_some_and(|guard| guard.is_some()) {
                return Ok(());
            }
            let service = env.new_string("power")?;
            let manager = env
                .call_method(
                    activity,
                    jni_str!("getSystemService"),
                    jni_sig!((java.lang.String) -> java.lang.Object),
                    &[JValue::Object(service.as_ref())],
                )?
                .l()?;
            let name = env.new_string("darky:termux-wake-lock")?;
            let lock = env
                .call_method(
                    &manager,
                    jni_str!("newWakeLock"),
                    jni_sig!("(ILjava/lang/String;)Landroid/os/PowerManager$WakeLock;"),
                    &[JValue::Int(1), JValue::Object(name.as_ref())],
                )?
                .l()?;
            env.call_method(
                &lock,
                jni_str!("setReferenceCounted"),
                jni_sig!("(Z)V"),
                &[JValue::Bool(false)],
            )?;
            env.call_method(&lock, jni_str!("acquire"), jni_sig!("()V"), &[])?;
            if let Ok(mut slot) = WAKE_LOCK.write() {
                *slot = Some(env.new_global_ref(&lock)?);
            }
        } else if let Some(global) = WAKE_LOCK.write().ok().and_then(|mut slot| slot.take()) {
            let lock = env.new_local_ref(global.as_obj())?;
            let _ = env.call_method(&lock, jni_str!("release"), jni_sig!("()V"), &[]);
        }
        Ok(())
    });
    if let Some(Err(err)) = result {
        log::warn!("could not update wake lock: {err:?}");
    }
}

fn setup_storage_symlinks_for(paths: &TermuxPaths) -> Result<(), String> {
    let storage = paths.host_home.join("storage");
    if storage.symlink_metadata().is_ok() {
        let _ = fs::remove_dir_all(&storage);
        let _ = fs::remove_file(&storage);
    }
    fs::create_dir_all(&storage)
        .map_err(|err| format!("could not create {}: {err}", storage.display()))?;
    let root =
        android_external_storage_root().unwrap_or_else(|| PathBuf::from("/storage/emulated/0"));
    let root = root.to_string_lossy().trim_end_matches('/').to_string();
    let target = |rel: &str| {
        if rel.is_empty() {
            root.clone()
        } else {
            format!("{root}/{rel}")
        }
    };
    let app_files = android_external_files_dir()
        .map(|path| path.to_string_lossy().trim_end_matches('/').to_string())
        .unwrap_or_else(|| target("Android/data/dev.darky.darky/files"));
    let media = target("Android/media/dev.darky.darky");
    let shared = root.clone();
    let links = [
        ("shared", shared),
        ("documents", target("Documents")),
        ("downloads", target("Download")),
        ("dcim", target("DCIM")),
        ("pictures", target("Pictures")),
        ("music", target("Music")),
        ("movies", target("Movies")),
        ("podcasts", target("Podcasts")),
        ("audiobooks", target("Audiobooks")),
        ("external-0", app_files),
        ("media-0", media),
    ];
    for (name, target) in links {
        let link = storage.join(name);
        symlink(target, &link)
            .map_err(|err| format!("could not create storage link {name}: {err}"))?;
    }
    Ok(())
}

fn setup_storage_symlinks() -> Result<(), String> {
    let Some(paths) = TERMUX_PATHS.read().ok().and_then(|guard| guard.clone()) else {
        return Err("Termux paths are not initialized".to_string());
    };
    setup_storage_symlinks_for(&paths)
}

fn parse_shell_words(input: &str) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            c if c.is_whitespace() => {
                if in_token {
                    args.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            '\'' => {
                in_token = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(c) => current.push(c),
                        None => return Err("unterminated single quote".to_string()),
                    }
                }
            }
            '"' => {
                in_token = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.next() {
                            Some(c @ ('$' | '`' | '"' | '\\')) => current.push(c),
                            Some('\n') => {}
                            Some(c) => {
                                current.push('\\');
                                current.push(c);
                            }
                            None => return Err("unterminated escape in double quote".to_string()),
                        },
                        Some(c) => current.push(c),
                        None => return Err("unterminated double quote".to_string()),
                    }
                }
            }
            '\\' => {
                in_token = true;
                match chars.next() {
                    Some('\n') => {}
                    Some(c) => current.push(c),
                    None => return Err("trailing escape".to_string()),
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                chars.next();
                in_token = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some('\\') => match chars.next() {
                            Some('n') => current.push('\n'),
                            Some('r') => current.push('\r'),
                            Some('t') => current.push('\t'),
                            Some('a') => current.push('\x07'),
                            Some('b') => current.push('\x08'),
                            Some('f') => current.push('\x0c'),
                            Some('v') => current.push('\x0b'),
                            Some('e') | Some('E') => current.push('\x1b'),
                            Some('\\') => current.push('\\'),
                            Some('\'') => current.push('\''),
                            Some('"') => current.push('"'),
                            Some('?') => current.push('?'),
                            Some('x') => {
                                let mut hex = String::new();
                                for _ in 0..2 {
                                    if let Some(c) = chars.peek().copied() {
                                        if c.is_ascii_hexdigit() {
                                            hex.push(c);
                                            chars.next();
                                        } else {
                                            break;
                                        }
                                    }
                                }
                                if let Ok(value) = u8::from_str_radix(&hex, 16) {
                                    current.push(value as char);
                                }
                            }
                            Some(c) if ('0'..='7').contains(&c) => {
                                let mut oct = String::from(c);
                                for _ in 0..2 {
                                    if let Some(c) = chars.peek().copied() {
                                        if ('0'..='7').contains(&c) {
                                            oct.push(c);
                                            chars.next();
                                        } else {
                                            break;
                                        }
                                    }
                                }
                                if let Ok(value) = u8::from_str_radix(&oct, 8) {
                                    current.push(value as char);
                                }
                            }
                            Some(c) => current.push(c),
                            None => return Err("unterminated ANSI-C quote".to_string()),
                        },
                        Some(c) => current.push(c),
                        None => return Err("unterminated ANSI-C quote".to_string()),
                    }
                }
            }
            c => {
                in_token = true;
                current.push(c);
            }
        }
    }
    if in_token {
        args.push(current);
    }
    Ok(args)
}

fn parse_am_options(args: &[String]) -> (Option<String>, Option<String>, Vec<(String, String)>) {
    let mut action = None;
    let mut data = None;
    let mut extras = Vec::new();
    let mut index = 1;
    while index < args.len() {
        match args[index].as_str() {
            "-a" => {
                if index + 1 < args.len() {
                    action = Some(args[index + 1].clone());
                    index += 2;
                } else {
                    break;
                }
            }
            "-d" => {
                if index + 1 < args.len() {
                    data = Some(args[index + 1].clone());
                    index += 2;
                } else {
                    break;
                }
            }
            "--es" | "--ez" | "--ei" | "--el" | "--ef" => {
                if index + 2 < args.len() {
                    extras.push((args[index + 1].clone(), args[index + 2].clone()));
                    index += 3;
                } else {
                    break;
                }
            }
            "--user" | "-n" | "-f" | "-p" => {
                index += 2;
            }
            _ => index += 1,
        }
    }
    (action, data, extras)
}

fn url_allowed(url: &str) -> bool {
    [
        "http://",
        "https://",
        "content://",
        "mailto:",
        "tel:",
        "sms:",
        "geo:",
    ]
    .iter()
    .any(|scheme| url.starts_with(scheme))
}

fn dispatch_am(args: &[String]) -> (i32, String, String) {
    let Some(command) = args.first().map(String::as_str) else {
        return (0, String::new(), String::new());
    };
    match command {
        "start" | "startservice" | "broadcast" => {
            let (action, data, extras) = parse_am_options(args);
            let action_text = action.unwrap_or_default();
            if command == "broadcast" && action_text == "com.termux.app.reload_style" {
                let wants_storage = extras
                    .iter()
                    .any(|(key, value)| {
                        key == "com.termux.app.reload_style" && value == "storage"
                    })
                    || data.as_deref().is_some_and(|value| value.contains("storage"));
                if wants_storage {
                    if let Err(err) = setup_storage_symlinks() {
                        return (1, String::new(), format!("{err}\n"));
                    }
                    request_storage_permission();
                }
                return (0, String::new(), String::new());
            }
            if command == "startservice" {
                match action_text.as_str() {
                    "com.termux.service_wake_lock" => set_wake_lock(true),
                    "com.termux.service_wake_unlock" => set_wake_lock(false),
                    _ => {}
                }
                return (0, String::new(), String::new());
            }
            if matches!(
                action_text.as_str(),
                "android.intent.action.VIEW" | "android.intent.action.SEND"
            ) {
                if let Some(uri) = data.as_deref() {
                    if url_allowed(uri) {
                        open_url(uri);
                        return (0, String::new(), String::new());
                    }
                    if uri.starts_with("file:") || uri.starts_with('/') {
                        return (
                            1,
                            String::new(),
                            "Darky am: opening local files is not supported; use a URL or content:// URI\n"
                                .to_string(),
                        );
                    }
                    return (
                        1,
                        String::new(),
                        format!("Darky am: unsupported URI scheme: {uri}\n"),
                    );
                }
            }
            if command == "broadcast" && data.is_some() && action_text.is_empty() {
                return (0, String::new(), String::new());
            }
            if action_text.is_empty() {
                return (
                    1,
                    String::new(),
                    "Darky am: missing intent action\n".to_string(),
                );
            }
            (0, String::new(), String::new())
        }
        "darky-clipboard-get" => match clipboard_load() {
            Some(text) => (0, text, String::new()),
            None => (0, String::new(), String::new()),
        },
        "darky-clipboard-set" => {
            let text = if args.len() > 1 {
                args[1..].join(" ")
            } else {
                String::new()
            };
            let _ = clipboard_store(&text);
            (0, String::new(), String::new())
        }
        "--help" | "-h" | "help" => (
            0,
            "Darky am commands: start, broadcast, startservice, darky-clipboard-get, darky-clipboard-set\n"
                .to_string(),
            String::new(),
        ),
        other => (
            1,
            String::new(),
            format!("Darky am: unsupported command: {other}\n"),
        ),
    }
}

fn read_am_command(stream: &mut UnixStream) -> Result<String, String> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                if let Some(pos) = chunk[..n].iter().position(|byte| *byte == 0) {
                    buffer.extend_from_slice(&chunk[..pos]);
                    break;
                }
                buffer.extend_from_slice(&chunk[..n]);
                if buffer.len() > 1024 * 1024 {
                    return Err("am command too large".to_string());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("read error: {err}")),
        }
    }
    Ok(String::from_utf8_lossy(&buffer).into_owned())
}

fn handle_am_client(mut stream: UnixStream) {
    let response = match read_am_command(&mut stream) {
        Ok(command) => match parse_shell_words(&command) {
            Ok(args) => dispatch_am(&args),
            Err(err) => (1, String::new(), format!("am parse error: {err}\n")),
        },
        Err(err) => (1, String::new(), format!("{err}\n")),
    };
    let (code, stdout, stderr) = response;
    let payload = format!("{}\0{}\0{}", code, stdout, stderr);
    let _ = stream.write_all(payload.as_bytes());
    let _ = stream.flush();
}

fn start_am_server(paths: &TermuxPaths) {
    if let Some(parent) = paths.am_socket.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let _ = fs::remove_file(&paths.am_socket);
    let listener = match UnixListener::bind(&paths.am_socket) {
        Ok(listener) => listener,
        Err(err) => {
            log::warn!(
                "could not bind Termux am socket {}: {err}",
                paths.am_socket.display()
            );
            return;
        }
    };
    let _ = fs::set_permissions(&paths.am_socket, fs::Permissions::from_mode(0o600));
    let _ = thread::Builder::new()
        .name("darky-am-server".into())
        .spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        let _ = thread::Builder::new()
                            .name("darky-am-client".into())
                            .spawn(move || handle_am_client(stream));
                    }
                    Err(err) => log::warn!("Termux am socket accept failed: {err}"),
                }
            }
        });
}

/// Called by `android-activity` on the native main loop thread.
///
/// May be invoked again if the Activity is destroyed and recreated.
#[no_mangle]
pub fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("darky"),
    );
    if let Ok(mut slot) = APP.write() {
        *slot = Some(app.clone());
    }
    let paths = prepare_environment(&app);
    start_am_server(&paths);
    start_termux_bootstrap(&app, paths);

    let event_loop = match EventLoop::builder().with_android_app(app).build() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            log::error!("could not start Android event loop: {err}");
            // The process is being reused after the Activity was destroyed;
            // winit cannot create a second EventLoop in the same process.
            std::process::exit(0);
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let app = App::new(proxy);
    if let Err(err) = event_loop.run_app(Box::new(app)) {
        log::error!("Android event loop error: {err}");
    }
    if let Ok(mut slot) = APP.write() {
        *slot = None;
    }
}
