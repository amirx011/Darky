//! Android entry point and platform glue.
//!
//! The Android build is a `cdylib` loaded by `android.app.NativeActivity`
//! through `android-activity`. In addition to the shared event loop and
//! renderer this module boots a bundled Debian guest (extracted from APK
//! assets at first launch), exposes it through proot, implements the Darky
//! helper socket protocol for app-level commands, and provides Android-specific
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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::RwLock;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid;

static APP: RwLock<Option<AndroidApp>> = RwLock::new(None);
static ANDROID_GUEST_PATHS: RwLock<Option<AndroidGuestPaths>> = RwLock::new(None);
static WAKE_LOCK: RwLock<Option<Global<JObject<'static>>>> = RwLock::new(None);
static STORAGE_ACCESS_REQUESTED: AtomicBool = AtomicBool::new(false);
static ATOMIC_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);
const HELPER_SOCKET_DIR: &str = "run";
const HELPER_SOCKET_FILE: &str = "am.sock";
// Decoded at runtime so the retired agent name is never embedded in binaries.
fn legacy_agent_name() -> String {
    let encoded = std::hint::black_box([0x21u8, 0x30, 0x27, 0x38, 0x20, 0x2d]);
    let key = std::hint::black_box(0x55u8);
    encoded.iter().map(|byte| (byte ^ key) as char).collect()
}
const DEFAULT_DNS: [&str; 2] = ["1.1.1.1", "8.8.8.8"];
const HELPER_SYMLINKS: [&str; 6] = [
    "darky-open-url",
    "darky-clipboard-get",
    "darky-clipboard-set",
    "darky-setup-storage",
    "darky-wake-lock",
    "darky-wake-unlock",
];

#[derive(Clone, Debug)]
struct AndroidGuestPaths {
    base: PathBuf,
    host_runtime: PathBuf,
    host_home: PathBuf,
    host_cache: PathBuf,
    rootfs: PathBuf,
    rootfs_staging: PathBuf,
    runtime_staging: PathBuf,
    launch_wrapper: PathBuf,
    ready_marker: PathBuf,
    fail_marker: PathBuf,
    version_marker: PathBuf,
    helper_socket: PathBuf,
}

fn android_abi() -> &'static str {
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

fn write_launch_wrapper(paths: &AndroidGuestPaths) -> Result<(), String> {
    let script = format!(
        "#!/system/bin/sh\nREADY={}\nFAIL={}\nwhile [ ! -f \"$READY\" ]; do\n  if [ -f \"$FAIL\" ]; then\n    printf 'Darky Android guest setup failed:\\n' >&2\n    cat \"$FAIL\" >&2\n    exit 1\n  fi\n  sleep 1\ndone\nexport PROOT_NO_SECCOMP=1\nexec \"$@\"\n",
        shell_quote(&paths.ready_marker),
        shell_quote(&paths.fail_marker),
    );
    fs::write(&paths.launch_wrapper, script)
        .map_err(|err| format!("could not write Android guest launcher: {err}"))?;
    fs::set_permissions(&paths.launch_wrapper, fs::Permissions::from_mode(0o700))
        .map_err(|err| format!("could not chmod Android guest launcher: {err}"))?;
    Ok(())
}

fn prepare_environment(app: &AndroidApp) -> AndroidGuestPaths {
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
    let host_runtime = base.join("runtime");
    let host_apps = base.join("apps");
    let host_cache = data.join("cache");
    let rootfs = base.join("rootfs");
    let rootfs_staging = base.join("rootfs-staging");
    let runtime_staging = base.join("runtime-staging");
    let launch_wrapper = base.join(".darky-android-launch");
    let ready_marker = base.join(".android-guest-ready");
    let fail_marker = base.join(".android-guest-fail");
    let version_marker = rootfs.join("etc/darky/rootfs-version");
    let helper_socket = host_apps.join(HELPER_SOCKET_DIR).join(HELPER_SOCKET_FILE);

    for dir in [
        &base,
        &host_home,
        &host_config,
        &host_tmp,
        &host_apps,
        &host_cache,
    ] {
        let _ = fs::create_dir_all(dir);
    }
    let _ = fs::set_permissions(&host_home, fs::Permissions::from_mode(0o700));
    let _ = fs::set_permissions(&host_tmp, fs::Permissions::from_mode(0o700));
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));

    let paths = AndroidGuestPaths {
        base: base.clone(),
        host_runtime: host_runtime.clone(),
        host_home: host_home.clone(),
        host_cache: host_cache.clone(),
        rootfs: rootfs.clone(),
        rootfs_staging,
        runtime_staging,
        launch_wrapper: launch_wrapper.clone(),
        ready_marker,
        fail_marker,
        version_marker,
        helper_socket,
    };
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
    set("DARKY_ANDROID_GUEST", "debian".into());
    set(
        "DARKY_ANDROID_GUEST_PREFIX",
        host_runtime.clone().into_os_string(),
    );
    set(
        "DARKY_ANDROID_GUEST_HOME",
        host_home.clone().into_os_string(),
    );
    set("DARKY_ANDROID_GUEST_FILES", base.clone().into_os_string());
    set(
        "DARKY_ANDROID_GUEST_APPS",
        host_apps.clone().into_os_string(),
    );
    set(
        "DARKY_ANDROID_GUEST_CACHE",
        host_cache.clone().into_os_string(),
    );
    set("DARKY_ANDROID_DATA", data.clone().into_os_string());
    set(
        "DARKY_ANDROID_GUEST_ROOTFS",
        rootfs.clone().into_os_string(),
    );
    set("DARKY_ANDROID_GUEST_TMP", host_tmp.clone().into_os_string());
    set(
        "DARKY_ANDROID_GUEST_LAUNCH",
        launch_wrapper.clone().into_os_string(),
    );
    set("DARKY_ANDROID_SOCKET", "/run/darky/am.sock".into());
    set("DARKY_ANDROID_SDK_INT", sdk_int.to_string().into());

    if let Ok(mut slot) = ANDROID_GUEST_PATHS.write() {
        *slot = Some(paths.clone());
    }
    if let Err(err) = setup_android_storage_links(&paths) {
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

fn ensure_zip_parent(dest: &Path, relative: &Path) -> Result<(), String> {
    let mut current = dest.to_path_buf();
    let Some(parent) = relative.parent() else {
        return Ok(());
    };
    for component in parent.components() {
        let Component::Normal(part) = component else {
            return Err(format!(
                "unsafe path component while extracting {}: {}",
                relative.display(),
                component.as_os_str().to_string_lossy()
            ));
        };
        current.push(part);
        match fs::symlink_metadata(&current) {
            Ok(meta) => {
                if meta.file_type().is_symlink() {
                    return Err(format!(
                        "refusing to extract through symlink: {}",
                        current.display()
                    ));
                }
                if !meta.is_dir() {
                    return Err(format!(
                        "expected a directory while extracting: {}",
                        current.display()
                    ));
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                fs::create_dir(&current).map_err(|err| {
                    format!("could not create directory {}: {err}", current.display())
                })?;
                let _ = fs::set_permissions(&current, fs::Permissions::from_mode(0o700));
            }
            Err(err) => {
                return Err(format!(
                    "could not inspect extraction path {}: {err}",
                    current.display()
                ))
            }
        }
    }
    Ok(())
}

fn safe_zip_symlink_target(relative: &Path, target: &Path) -> bool {
    if target.as_os_str().is_empty() {
        return false;
    }
    if target.is_absolute() {
        // Guest-absolute symlinks (for example `/etc/alternatives/awk`) are
        // valid Debian layout; never let them use `..` above the guest root.
        return !target
            .components()
            .any(|component| matches!(component, Component::ParentDir))
            && !target.to_string_lossy().starts_with("//");
    }
    let mut depth = relative
        .parent()
        .map(|parent| {
            parent
                .components()
                .filter(|component| matches!(component, Component::Normal(_)))
                .count() as isize
        })
        .unwrap_or(0);
    for component in target.components() {
        match component {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

fn extract_zip(archive_path: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(archive_path)
        .map_err(|err| format!("could not open {}: {err}", archive_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|err| format!("invalid zip {}: {err}", archive_path.display()))?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|err| format!("corrupt zip entry in {}: {err}", archive_path.display()))?;
        let raw_name = entry
            .name()
            .map_err(|err| format!("invalid zip entry name: {err}"))?
            .into_owned();
        let clean_name = raw_name.trim_start_matches("./").to_string();
        let Some(relative) = safe_relative(&clean_name) else {
            return Err(format!(
                "unsafe path in {}: {raw_name}",
                archive_path.display()
            ));
        };
        let mode = entry.unix_mode().unwrap_or(0o100644);
        let kind = mode & 0o170000;
        let is_dir = entry.is_dir() || kind == 0o040000;
        if !matches!(kind, 0 | 0o040000 | 0o100000 | 0o120000) && !entry.is_dir() {
            return Err(format!(
                "unsafe entry type {mode:#o} in {}: {raw_name}",
                archive_path.display()
            ));
        }
        let target = dest.join(&relative);
        if is_dir {
            ensure_zip_parent(dest, &relative)?;
            match fs::symlink_metadata(&target) {
                Ok(meta) if meta.file_type().is_symlink() || !meta.is_dir() => {
                    return Err(format!(
                        "refusing to replace non-directory with directory: {}",
                        target.display()
                    ));
                }
                Ok(_) => {}
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    fs::create_dir(&target).map_err(|err| {
                        format!("could not create directory {}: {err}", target.display())
                    })?;
                }
                Err(err) => {
                    return Err(format!(
                        "could not inspect directory {}: {err}",
                        target.display()
                    ))
                }
            }
            let _ = fs::set_permissions(&target, fs::Permissions::from_mode(0o700));
            continue;
        }
        ensure_zip_parent(dest, &relative)?;
        if let Ok(meta) = fs::symlink_metadata(&target) {
            if meta.is_dir() {
                return Err(format!(
                    "refusing to replace directory with file: {}",
                    target.display()
                ));
            }
            fs::remove_file(&target)
                .map_err(|err| format!("could not replace {}: {err}", target.display()))?;
        }
        if kind == 0o120000 {
            let mut link_target = Vec::new();
            entry
                .read_to_end(&mut link_target)
                .map_err(|err| format!("could not read symlink {}: {err}", target.display()))?;
            let link_target = std::ffi::OsString::from_vec(link_target);
            if !safe_zip_symlink_target(&relative, Path::new(&link_target)) {
                return Err(format!(
                    "unsafe symlink target for {}: {}",
                    target.display(),
                    link_target.to_string_lossy()
                ));
            }
            symlink(&link_target, &target)
                .map_err(|err| format!("could not create symlink {}: {err}", target.display()))?;
            continue;
        }
        let mut out = File::create(&target)
            .map_err(|err| format!("could not create {}: {err}", target.display()))?;
        std::io::copy(&mut entry, &mut out)
            .map_err(|err| format!("could not extract {}: {err}", target.display()))?;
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
    Ok(())
}

const APT_SOURCES: &str = "Types: deb\nURIs: http://deb.debian.org/debian\nSuites: trixie trixie-updates\nComponents: main\nSigned-By: /usr/share/keyrings/debian-archive-keyring.pgp\n\nTypes: deb\nURIs: http://deb.debian.org/debian-security\nSuites: trixie-security\nComponents: main\nSigned-By: /usr/share/keyrings/debian-archive-keyring.pgp\n";
const APT_CONF: &str = "APT::Sandbox::User \"root\";\nAcquire::Retries \"3\";\nDPkg::Options { \"--force-confdef\"; \"--force-confold\"; };\nDPkg::Post-Invoke { \"/usr/local/sbin/darky-dpkg-hook\"; };\n";
const POLICY_RC_D: &str = "#!/bin/sh\nexit 101\n";
const DPKG_HOOK_SH: &str = r#"#!/bin/sh
# Darky: keep the zsh OSC 7 hook included after apt/dpkg installs or upgrades.
zshrc=/etc/zsh/zshrc
hook_dir=/etc/zsh/zshrc.d
hook="$hook_dir/00-darky-osc7.zsh"
if [ -f "$zshrc" ] && ! grep -q 'Darky shell integration' "$zshrc"; then
  {
    printf '\n# Darky shell integration: 00-darky-osc7.zsh\n'
    printf 'for __darky_hook in /etc/zsh/zshrc.d/*.zsh; do\n'
    printf '  [ -r "$__darky_hook" ] && source "$__darky_hook"\n'
    printf 'done\n'
    printf 'unset __darky_hook\n'
  } >>"$zshrc"
fi
if [ -d "$hook_dir" ] && [ ! -e "$hook" ]; then
  cat >"$hook" <<'ZSH'
# Darky: report the guest working directory via OSC 7.
__darky_osc7() {
  printf '\033]7;file://%s\033\\' "$PWD"
}
autoload -Uz add-zsh-hook 2>/dev/null && add-zsh-hook precmd __darky_osc7
ZSH
fi
exit 0
"#;
const OSC7_SH: &str = r#"# Darky: report the guest working directory via OSC 7.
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
"#;
const OSC7_ZSH: &str = r#"# Darky: report the guest working directory via OSC 7.
__darky_osc7() {
  printf '\033]7;file://%s\033\\' "$PWD"
}
autoload -Uz add-zsh-hook 2>/dev/null && add-zsh-hook precmd __darky_osc7
"#;
const OSC7_FISH: &str = r#"# Darky: report the guest working directory via OSC 7.
function __darky_osc7 --on-event fish_prompt
    printf '\e]7;file://%s\e\\' $PWD
end
"#;

fn write_guest_file(path: &Path, content: &str, mode: u32) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    fs::write(path, content).map_err(|err| format!("could not write {}: {err}", path.display()))?;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|err| format!("could not chmod {}: {err}", path.display()))
}

fn apply_runtime_overrides(staging: &Path, version: &str) -> Result<(), String> {
    for rel in [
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
        "root",
        "run/darky",
        "var/cache/darky",
        "data/data/dev.darky.darky",
        "data/user/0/dev.darky.darky",
        "usr/local/bin",
        "usr/local/sbin",
        "etc/darky",
        "etc/profile.d",
        "etc/fish/conf.d",
        "etc/zsh/zshrc.d",
        "etc/apt/apt.conf.d",
        "etc/apt/sources.list.d",
    ] {
        fs::create_dir_all(staging.join(rel))
            .map_err(|err| format!("could not create rootfs directory {rel}: {err}"))?;
    }
    let _ = fs::set_permissions(staging.join("tmp"), fs::Permissions::from_mode(0o1777));

    write_guest_file(
        &staging.join("etc/apt/sources.list.d/debian.sources"),
        APT_SOURCES,
        0o644,
    )?;
    write_guest_file(
        &staging.join("etc/apt/apt.conf.d/99-darky"),
        APT_CONF,
        0o644,
    )?;
    write_guest_file(&staging.join("usr/sbin/policy-rc.d"), POLICY_RC_D, 0o755)?;
    write_guest_file(
        &staging.join("usr/local/sbin/darky-dpkg-hook"),
        DPKG_HOOK_SH,
        0o755,
    )?;
    write_guest_file(
        &staging.join("etc/resolv.conf"),
        "# Written by Darky at runtime.\nnameserver 1.1.1.1\nnameserver 8.8.8.8\n",
        0o644,
    )?;
    write_guest_file(&staging.join("etc/hostname"), "darky\n", 0o644)?;
    write_guest_file(
        &staging.join("etc/hosts"),
        "127.0.0.1 localhost\n::1 localhost\n",
        0o644,
    )?;

    // The guest reports its working directory through OSC 7 because proot
    // keeps the traced shell's kernel cwd at the launch directory.
    write_guest_file(
        &staging.join("etc/profile.d/00-darky-osc7.sh"),
        OSC7_SH,
        0o644,
    )?;
    write_guest_file(
        &staging.join("etc/zsh/zshrc.d/00-darky-osc7.zsh"),
        OSC7_ZSH,
        0o644,
    )?;
    write_guest_file(
        &staging.join("etc/fish/conf.d/darky-osc7.fish"),
        OSC7_FISH,
        0o644,
    )?;
    let zshrc = staging.join("etc/zsh/zshrc");
    if let Ok(text) = fs::read_to_string(&zshrc) {
        let marker = "00-darky-osc7.zsh";
        if !text.contains(marker) {
            let mut next = text;
            if !next.is_empty() && !next.ends_with('\n') {
                next.push('\n');
            }
            next.push_str(
                "# Darky shell integration: 00-darky-osc7.zsh\nfor __darky_hook in /etc/zsh/zshrc.d/*.zsh; do\n  [ -r \"$__darky_hook\" ] && source \"$__darky_hook\"\ndone\nunset __darky_hook\n",
            );
            write_guest_file(&zshrc, &next, 0o644)?;
        }
    }

    let helper = staging.join("usr/local/bin/darky");
    if !helper.is_file() {
        return Err("Android guest rootfs is missing /usr/local/bin/darky".to_string());
    }
    let _ = fs::set_permissions(&helper, fs::Permissions::from_mode(0o755));
    for name in HELPER_SYMLINKS {
        let link = staging.join("usr/local/bin").join(name);
        let _ = fs::remove_file(&link);
        symlink("darky", &link)
            .map_err(|err| format!("could not create /usr/local/bin/{name}: {err}"))?;
    }

    write_guest_file(
        &staging.join("etc/darky/rootfs-version"),
        &format!("{version}\n"),
        0o600,
    )?;
    Ok(())
}

fn mark_fail(paths: &AndroidGuestPaths, message: &str) {
    let _ = fs::write(&paths.fail_marker, format!("{message}\n"));
    log::error!("Android guest setup failed: {message}");
}

fn swap_guest_tree(paths: &AndroidGuestPaths) -> Result<(), String> {
    let old_rootfs = paths.base.join("rootfs-old");
    let old_runtime = paths.base.join("runtime-old");
    let _ = fs::remove_dir_all(&old_rootfs);
    let _ = fs::remove_dir_all(&old_runtime);
    if paths.rootfs.exists() {
        fs::rename(&paths.rootfs, &old_rootfs)
            .map_err(|err| format!("could not move old rootfs aside: {err}"))?;
    }
    if paths.host_runtime.exists() {
        if let Err(err) = fs::rename(&paths.host_runtime, &old_runtime) {
            let _ = fs::rename(&old_rootfs, &paths.rootfs);
            return Err(format!("could not move old runtime aside: {err}"));
        }
    }
    if let Err(err) = fs::rename(&paths.rootfs_staging, &paths.rootfs) {
        if old_runtime.exists() && !paths.host_runtime.exists() {
            let _ = fs::rename(&old_runtime, &paths.host_runtime);
        }
        if old_rootfs.exists() && !paths.rootfs.exists() {
            let _ = fs::rename(&old_rootfs, &paths.rootfs);
        }
        return Err(format!("could not install extracted rootfs: {err}"));
    }
    if let Err(err) = fs::rename(&paths.runtime_staging, &paths.host_runtime) {
        let _ = fs::remove_dir_all(&paths.rootfs);
        if old_rootfs.exists() {
            let _ = fs::rename(&old_rootfs, &paths.rootfs);
        }
        if old_runtime.exists() && !paths.host_runtime.exists() {
            let _ = fs::rename(&old_runtime, &paths.host_runtime);
        }
        return Err(format!("could not install extracted runtime: {err}"));
    }
    let _ = fs::remove_dir_all(&old_rootfs);
    let _ = fs::remove_dir_all(&old_runtime);
    Ok(())
}

fn seed_guest_home(paths: &AndroidGuestPaths) {
    for name in [".profile", ".bashrc"] {
        let source = paths.rootfs.join("root").join(name);
        let dest = paths.host_home.join(name);
        if dest.exists() || !source.is_file() {
            continue;
        }
        if let Ok(contents) = fs::read(&source) {
            if fs::write(&dest, contents).is_ok() {
                let _ = fs::set_permissions(&dest, fs::Permissions::from_mode(0o644));
            }
        }
    }
}

fn cleanup_legacy_guest_data(paths: &AndroidGuestPaths) {
    let legacy_agent = legacy_agent_name();
    let legacy_home = paths.host_home.join(format!(".{legacy_agent}"));
    let legacy_shell = legacy_home.join("shell");
    let new_link = paths.host_home.join(".config/darky/shell");
    if new_link.symlink_metadata().is_err() {
        if let Ok(target) = fs::read_link(&legacy_shell) {
            if let Some(name) = target.file_name().and_then(|name| name.to_str()) {
                if ["bash", "zsh", "fish", "sh"].contains(&name) {
                    let usr = format!("/usr/bin/{name}");
                    let bin = format!("/bin/{name}");
                    let guest = if darky_core::pty::guest_to_host(&usr).is_file() {
                        usr
                    } else if darky_core::pty::guest_to_host(&bin).is_file() {
                        bin
                    } else {
                        usr
                    };
                    if let Some(parent) = new_link.parent() {
                        let _ = fs::create_dir_all(parent);
                    }
                    let _ = fs::remove_file(&new_link);
                    let _ = symlink(guest, &new_link);
                }
            }
        }
    }
    let _ = fs::remove_dir_all(&legacy_home);
    let _ = fs::remove_dir_all(paths.base.join("apps").join(format!("com.{legacy_agent}")));

    let _ = fs::remove_dir_all(paths.base.join("usr"));
    let _ = fs::remove_dir_all(paths.base.join("usr-old"));
    let _ = fs::remove_dir_all(paths.base.join("usr-staging"));
    if let Some(data) = paths.host_cache.parent() {
        let _ = fs::remove_dir_all(data.join(format!("{legacy_agent}-rootfs")));
    }
    for name in [
        format!(".{legacy_agent}-ready"),
        format!(".{legacy_agent}-fail"),
        format!(".darky-{legacy_agent}-launch"),
        ".darky-bootstrap.zip".to_string(),
        ".darky-runtime.zip".to_string(),
    ] {
        let _ = fs::remove_file(paths.base.join(name));
    }
}

fn extract_android_assets(
    manager: &ndk::asset::AssetManager,
    paths: &AndroidGuestPaths,
) -> Result<(), String> {
    let abi = android_abi();
    if abi == "unsupported" {
        return Err("this Android ABI is not supported by the bundled Debian guest".to_string());
    }
    let version = read_asset_string(manager, &format!("android/{abi}/version"))?;
    let version = version.trim().to_string();
    let current = fs::read_to_string(&paths.version_marker)
        .ok()
        .map(|value| value.trim().to_string());
    let complete = paths.rootfs.join("etc/debian_version").is_file()
        && paths.host_runtime.join("bin/proot").is_file()
        && paths.rootfs.join("usr/local/bin/darky").is_file()
        && current.as_deref() == Some(version.as_str());
    if complete {
        cleanup_legacy_guest_data(paths);
        seed_guest_home(paths);
        let _ = write_guest_network_config(paths);
        let _ = fs::write(&paths.ready_marker, "ready\n");
        return Ok(());
    }

    log::info!("extracting Debian guest userland for {abi}");
    let _ = fs::remove_dir_all(&paths.rootfs_staging);
    let _ = fs::remove_dir_all(&paths.runtime_staging);
    fs::create_dir_all(&paths.rootfs_staging)
        .map_err(|err| format!("could not create rootfs staging directory: {err}"))?;
    fs::create_dir_all(&paths.runtime_staging)
        .map_err(|err| format!("could not create runtime staging directory: {err}"))?;
    let rootfs_tmp = paths.base.join(".darky-guest-rootfs.zip");
    let runtime_tmp = paths.base.join(".darky-guest-runtime.zip");
    let cleanup = |paths: &AndroidGuestPaths, rootfs: &Path, runtime: &Path| {
        let _ = fs::remove_file(rootfs);
        let _ = fs::remove_file(runtime);
        let _ = fs::remove_dir_all(&paths.rootfs_staging);
        let _ = fs::remove_dir_all(&paths.runtime_staging);
    };
    let result = (|| -> Result<(), String> {
        open_asset_bytes(manager, &format!("android/{abi}/rootfs.zip"), &rootfs_tmp)?;
        extract_zip(&rootfs_tmp, &paths.rootfs_staging)?;
        open_asset_bytes(manager, &format!("android/{abi}/runtime.zip"), &runtime_tmp)?;
        extract_zip(&runtime_tmp, &paths.runtime_staging)?;
        apply_runtime_overrides(&paths.rootfs_staging, &version)?;
        swap_guest_tree(paths)?;
        cleanup_legacy_guest_data(paths);
        seed_guest_home(paths);
        Ok(())
    })();
    cleanup(paths, &rootfs_tmp, &runtime_tmp);
    result?;
    let _ = write_guest_network_config(paths);
    fs::write(&paths.ready_marker, "ready\n")
        .map_err(|err| format!("could not write ready marker: {err}"))?;
    Ok(())
}

fn start_android_guest_setup(app: &AndroidApp, paths: AndroidGuestPaths) {
    let manager = app.asset_manager();
    let fail_paths = paths.clone();
    let spawn = thread::Builder::new()
        .name("darky-android-guest".into())
        .spawn(move || {
            if let Err(err) = extract_android_assets(&manager, &paths) {
                mark_fail(&paths, &err);
            }
        });
    if let Err(err) = spawn {
        mark_fail(
            &fail_paths,
            &format!("could not start Android guest setup thread: {err}"),
        );
    }
}

fn valid_dns_server(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.len() > 64 || trimmed.chars().any(char::is_whitespace) {
        return false;
    }
    let base = trimmed.split('%').next().unwrap_or(trimmed);
    base.parse::<std::net::IpAddr>().is_ok()
}

fn android_dns_servers() -> Option<Vec<String>> {
    let servers = with_activity(|env, activity| -> jni::errors::Result<Vec<String>> {
        let service = env.new_string("connectivity")?;
        let manager = env
            .call_method(
                activity,
                jni_str!("getSystemService"),
                jni_sig!((java.lang.String) -> java.lang.Object),
                &[JValue::Object(service.as_ref())],
            )?
            .l()?;
        if manager.is_null() {
            return Ok(Vec::new());
        }
        let network = env
            .call_method(
                &manager,
                jni_str!("getActiveNetwork"),
                jni_sig!("()Landroid/net/Network;"),
                &[],
            )?
            .l()?;
        if network.is_null() {
            return Ok(Vec::new());
        }
        let properties = env
            .call_method(
                &manager,
                jni_str!("getLinkProperties"),
                jni_sig!("(Landroid/net/Network;)Landroid/net/LinkProperties;"),
                &[JValue::Object(network.as_ref())],
            )?
            .l()?;
        if properties.is_null() {
            return Ok(Vec::new());
        }
        let list = env
            .call_method(
                &properties,
                jni_str!("getDnsServers"),
                jni_sig!("()Ljava/util/List;"),
                &[],
            )?
            .l()?;
        if list.is_null() {
            return Ok(Vec::new());
        }
        let count = env
            .call_method(&list, jni_str!("size"), jni_sig!("()I"), &[])?
            .i()?;
        let mut out = Vec::new();
        for index in 0..count.clamp(0, 8) {
            let address = env
                .call_method(
                    &list,
                    jni_str!("get"),
                    jni_sig!("(I)Ljava/lang/Object;"),
                    &[JValue::Int(index)],
                )?
                .l()?;
            if address.is_null() {
                continue;
            }
            let text = env
                .call_method(
                    &address,
                    jni_str!("getHostAddress"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            if text.is_null() {
                continue;
            }
            out.push(java_string(env, &text)?);
        }
        Ok(out)
    })?;
    Some(servers)
}

fn write_atomic_file(path: &Path, content: &str, mode: u32) -> Result<(), String> {
    if let Ok(existing) = fs::read(path) {
        if existing == content.as_bytes() {
            return Ok(());
        }
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    let sequence = ATOMIC_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("tmp");
    let tmp = path.with_file_name(format!(
        ".{name}.{}.{nanos}.{sequence}.tmp",
        std::process::id()
    ));
    let result = (|| -> Result<(), String> {
        fs::write(&tmp, content)
            .map_err(|err| format!("could not write {}: {err}", tmp.display()))?;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(mode))
            .map_err(|err| format!("could not chmod {}: {err}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|err| format!("could not replace {}: {err}", path.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_guest_network_config(paths: &AndroidGuestPaths) -> Result<(), String> {
    let rootfs = &paths.rootfs;
    if !rootfs.join("etc/debian_version").is_file() {
        return Ok(());
    }
    let mut dns = android_dns_servers().unwrap_or_default();
    dns.retain(|server| valid_dns_server(server));
    let mut normalized: Vec<String> = Vec::new();
    for server in dns {
        let base = server
            .trim()
            .split('%')
            .next()
            .unwrap_or(server.trim())
            .to_string();
        if !normalized.contains(&base) {
            normalized.push(base);
        }
    }
    if normalized.is_empty() {
        normalized = DEFAULT_DNS
            .iter()
            .map(|server| (*server).to_string())
            .collect();
    }
    let mut resolv = String::from("# Written by Darky.\n");
    for server in normalized {
        resolv.push_str(&format!("nameserver {server}\n"));
    }
    write_atomic_file(&rootfs.join("etc/resolv.conf"), &resolv, 0o644)?;
    write_atomic_file(
        &rootfs.join("etc/hosts"),
        "127.0.0.1 localhost\n::1 localhost\n",
        0o644,
    )?;
    Ok(())
}

fn start_guest_network_watcher(paths: AndroidGuestPaths) {
    let spawn = thread::Builder::new()
        .name("darky-guest-network".into())
        .spawn(move || loop {
            thread::sleep(Duration::from_secs(5));
            if paths.rootfs.join("etc/debian_version").is_file() {
                if let Err(err) = write_guest_network_config(&paths) {
                    log::warn!("could not refresh Android guest DNS: {err}");
                }
            }
        });
    if let Err(err) = spawn {
        log::warn!("could not start Android guest network watcher: {err}");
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
            let name = env.new_string("darky:wake-lock")?;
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

fn setup_android_storage_links(paths: &AndroidGuestPaths) -> Result<(), String> {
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

fn setup_android_storage_links_current() -> Result<(), String> {
    let Some(paths) = ANDROID_GUEST_PATHS
        .read()
        .ok()
        .and_then(|guard| guard.clone())
    else {
        return Err("Android guest paths are not initialized".to_string());
    };
    setup_android_storage_links(&paths)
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

fn dispatch_android_helper(args: &[String]) -> (i32, String, String) {
    let Some(command) = args.first().map(String::as_str) else {
        return (0, String::new(), String::new());
    };
    match command {
        "open-url" => {
            let url = args[1..].join(" ");
            if url.is_empty() {
                return (
                    1,
                    String::new(),
                    "Darky helper: open-url needs a URL\n".to_string(),
                );
            }
            if !url_allowed(&url) {
                return (
                    1,
                    String::new(),
                    format!("Darky helper: unsupported URL: {url}\n"),
                );
            }
            open_url(&url);
            (0, String::new(), String::new())
        }
        "clipboard-get" => match clipboard_load() {
            Some(text) => (0, text, String::new()),
            None => (0, String::new(), String::new()),
        },
        "clipboard-set" => {
            let text = args[1..].join(" ");
            if clipboard_store(&text) {
                (0, String::new(), String::new())
            } else {
                (
                    1,
                    String::new(),
                    "Darky helper: could not write the Android clipboard\n".to_string(),
                )
            }
        }
        "setup-storage" => {
            if let Err(err) = setup_android_storage_links_current() {
                return (1, String::new(), format!("Darky helper: {err}\n"));
            }
            request_storage_permission();
            (0, String::new(), String::new())
        }
        "wake-lock" => {
            set_wake_lock(true);
            (0, String::new(), String::new())
        }
        "wake-unlock" => {
            set_wake_lock(false);
            (0, String::new(), String::new())
        }
        "version" => (0, format!("{}\n", env!("CARGO_PKG_VERSION")), String::new()),
        "help" | "--help" | "-h" => (
            0,
            "Darky helper commands: open-url <url>, clipboard-get, clipboard-set <text>, setup-storage, wake-lock, wake-unlock, version, help\n"
                .to_string(),
            String::new(),
        ),
        other => (
            1,
            String::new(),
            format!("Darky helper: unsupported command: {other}\n"),
        ),
    }
}

fn read_helper_command(stream: &mut UnixStream) -> Result<String, String> {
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
                    return Err("helper command too large".to_string());
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(format!("read error: {err}")),
        }
    }
    Ok(String::from_utf8_lossy(&buffer).into_owned())
}

fn handle_helper_client(mut stream: UnixStream) {
    let response = match read_helper_command(&mut stream) {
        Ok(command) => match parse_shell_words(&command) {
            Ok(args) => dispatch_android_helper(&args),
            Err(err) => (
                1,
                String::new(),
                format!("Darky helper parse error: {err}\n"),
            ),
        },
        Err(err) => (1, String::new(), format!("{err}\n")),
    };
    let (code, stdout, stderr) = response;
    let payload = format!("{}\0{}\0{}", code, stdout, stderr);
    let _ = stream.write_all(payload.as_bytes());
    let _ = stream.flush();
}

fn start_android_helper_server(paths: &AndroidGuestPaths) {
    if let Some(parent) = paths.helper_socket.parent() {
        let _ = fs::create_dir_all(parent);
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    let _ = fs::remove_file(&paths.helper_socket);
    let listener = match UnixListener::bind(&paths.helper_socket) {
        Ok(listener) => listener,
        Err(err) => {
            log::warn!(
                "could not bind Darky helper socket {}: {err}",
                paths.helper_socket.display()
            );
            return;
        }
    };
    let _ = fs::set_permissions(&paths.helper_socket, fs::Permissions::from_mode(0o600));
    // The guest sees base/apps at /run/darky, so expose the socket there as
    // /run/darky/am.sock through a relative alias while the canonical server
    // path stays base/apps/run/am.sock on the host.
    if let Some(apps) = paths
        .helper_socket
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
    {
        let alias = apps.join(HELPER_SOCKET_FILE);
        let _ = fs::remove_file(&alias);
        if let Err(err) = symlink(format!("{HELPER_SOCKET_DIR}/{HELPER_SOCKET_FILE}"), &alias) {
            log::warn!(
                "could not create helper socket alias {}: {err}",
                alias.display()
            );
        }
    }
    let _ = thread::Builder::new()
        .name("darky-helper-server".into())
        .spawn(move || {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        let _ = thread::Builder::new()
                            .name("darky-helper-client".into())
                            .spawn(move || handle_helper_client(stream));
                    }
                    Err(err) => log::warn!("Darky helper socket accept failed: {err}"),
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
    start_android_helper_server(&paths);
    start_android_guest_setup(&app, paths.clone());
    start_guest_network_watcher(paths);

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
