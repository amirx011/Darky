//! Android entry point and platform glue.
//!
//! The Android build is a `cdylib` loaded by `android.app.NativeActivity`
//! through `android-activity`. The event loop, renderer and emulator are the
//! same ones the desktop app uses; this module only prepares the sandbox
//! paths, environment and lifecycle entry point.

use crate::{App, ControlFlow, EventLoop};
use jni::objects::{JObject, JString, JValue};
use jni::vm::JavaVM;
use jni::{jni_sig, jni_str};
use std::path::PathBuf;
use std::sync::RwLock;
use winit::platform::android::activity::AndroidApp;
use winit::platform::android::EventLoopBuilderExtAndroid;

static APP: RwLock<Option<AndroidApp>> = RwLock::new(None);

/// Run `f` on an attached JNI thread with the current Activity object.
fn with_activity<R>(
    f: impl FnOnce(&mut jni::Env<'_>, &JObject<'_>) -> jni::errors::Result<R>,
) -> Option<R> {
    let guard = APP.read().ok()?;
    let app = guard.as_ref()?;
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
    vm.attach_current_thread(|env| -> jni::errors::Result<R> {
        // SAFETY: android-activity guarantees the Activity reference is valid
        // for the lifetime of the AndroidApp and until MainEvent::Destroy.
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr)? };
        f(env, activity.as_ref())
    })
    .ok()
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

pub fn clipboard_store(text: &str) {
    let result = with_activity(|env, activity| {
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
    if result.is_none() {
        log::warn!("could not write Android clipboard");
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
        let raw = string_obj.as_raw();
        let jstr = unsafe { env.as_cast_raw::<JString>(&raw)? };
        Ok(Some(jstr.try_to_string(env)?))
    });
    if result.is_none() {
        log::warn!("could not read Android clipboard");
    }
    result.flatten()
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

fn prepare_environment(app: &AndroidApp) {
    let base = app
        .internal_data_path()
        .unwrap_or_else(|| PathBuf::from("/data/local/tmp/darky"));
    let home = base.join("home");
    let config = base.join("config");
    let tmp = base.join("tmp");
    for dir in [&home, &config, &tmp] {
        let _ = std::fs::create_dir_all(dir);
    }

    let set = |key: &str, value: std::ffi::OsString| {
        // Called once on the Android main thread before any threads start.
        std::env::set_var(key, value);
    };
    set("HOME", home.into_os_string());
    set("XDG_CONFIG_HOME", config.into_os_string());
    set("TMPDIR", tmp.into_os_string());
    set("SHELL", "/system/bin/sh".into());
    set(
        "PATH",
        "/system/bin:/system/xbin:/product/bin:/apex/com.android.runtime/bin".into(),
    );
    set("TERM", "xterm-256color".into());
    set("DARKY_ANDROID", "1".into());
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
    prepare_environment(&app);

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
