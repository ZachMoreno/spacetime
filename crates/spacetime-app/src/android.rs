//! What Android does differently: permissions, its cameras, and staying alive
//! in the background. The other half is `Native.kt`.

use anyhow::{Context, Result, anyhow};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use spacetime_session::{CameraName, CameraSystem};
use std::io::{PipeReader, PipeWriter};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::sync::OnceLock;
use tokio::sync::watch;

struct Java {
    vm: JavaVM,
    /// `Native`. Kept because threads started by Rust can't look up the app's
    /// own classes.
    native: GlobalRef,
}

static JAVA: OnceLock<Java> = OnceLock::new();
/// Whether the user has answered the permission requests, either way.
static ANSWERED: OnceLock<watch::Sender<bool>> = OnceLock::new();

fn answered() -> &'static watch::Sender<bool> {
    ANSWERED.get_or_init(|| watch::Sender::new(false))
}

/// Called before the app starts, with the application context.
#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_init(
    env: JNIEnv,
    native: JClass,
    context: JObject,
) {
    // The activity can be created again within one process.
    if JAVA.get().is_some() {
        return;
    }
    let config = android_logger::Config::default()
        .with_max_level(log::LevelFilter::Info)
        .with_tag("spacetime");
    android_logger::init_once(config);
    let kept = (|| {
        let (vm, native) = (env.get_java_vm()?, env.new_global_ref(native)?);
        Ok::<_, jni::errors::Error>((vm, native, env.new_global_ref(context)?))
    })();
    match kept {
        Ok((vm, native, context)) => {
            // Safety: both outlive the process; the reference is never freed.
            // The network and audio libraries find Android through these.
            unsafe {
                ndk_context::initialize_android_context(
                    vm.get_java_vm_pointer().cast(),
                    context.as_obj().as_raw().cast(),
                );
            }
            std::mem::forget(context);
            let _ = JAVA.set(Java { vm, native });
        }
        Err(e) => log::error!("starting up: {e}"),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_permissionsAnswered(_: JNIEnv, _: JClass) {
    answered().send_replace(true);
}

/// Wait for the user to answer the permission requests. Opening a device any
/// earlier would fail.
pub async fn permissions() {
    let _ = answered().subscribe().wait_for(|done| *done).await;
}

fn with_java<T>(f: impl FnOnce(&mut JNIEnv, &JClass) -> jni::errors::Result<T>) -> Result<T> {
    let java = JAVA.get().context("Android isn't ready")?;
    let mut env = java.vm.attach_current_thread()?;
    // Safety: `native` is a class, and the borrow doesn't outlive it.
    let class = unsafe { JClass::from_raw(java.native.as_obj().as_raw()) };
    f(&mut env, &class).map_err(|e| {
        // Left pending, an exception would break the next call.
        let _ = env.exception_describe();
        let _ = env.exception_clear();
        anyhow!("Android: {e}")
    })
}

/// Keep the microphone, camera and network going while another app is open.
pub fn in_session(yes: bool) {
    let result = with_java(|env, native| {
        env.call_static_method(native, "inSession", "(Z)V", &[JValue::from(yes)])
            .map(drop)
    });
    if let Err(e) = result {
        log::error!("background service: {e:#}");
    }
}

/// Put `text` on the clipboard.
pub fn copy(text: &str) -> Result<()> {
    with_java(|env, native| {
        let text = env.new_string(text)?;
        env.call_static_method(
            native,
            "copy",
            "(Ljava/lang/String;)V",
            &[JValue::from(&text)],
        )
        .map(drop)
    })
}

#[derive(Debug)]
pub struct PhoneCameras;

impl CameraSystem for PhoneCameras {
    fn list(&self) -> Vec<CameraName> {
        let names = with_java(|env, native| {
            let names = env
                .call_static_method(native, "cameraNames", "()Ljava/lang/String;", &[])?
                .l()?;
            Ok(String::from(env.get_string(&JString::from(names))?))
        });
        match names {
            // One per line, in the order they're numbered.
            Ok(names) => (0..)
                .zip(names.lines())
                .map(|(index, name)| CameraName {
                    index,
                    name: name.into(),
                })
                .collect(),
            Err(e) => {
                log::error!("listing cameras: {e:#}");
                Vec::new()
            }
        }
    }

    fn open(
        &self,
        index: Option<u32>,
        output: PipeWriter,
        commands: PipeReader,
    ) -> Result<(), String> {
        let (output, commands) = (OwnedFd::from(output), OwnedFd::from(commands));
        with_java(|env, native| {
            let args = [
                JValue::from(index.map_or(-1, |i| i as i32)),
                // Kotlin owns and closes these from here on.
                JValue::from(output.into_raw_fd()),
                JValue::from(commands.into_raw_fd()),
            ];
            env.call_static_method(native, "openCamera", "(III)V", &args)
                .map(drop)
        })
        .map_err(|e| format!("{e:#}"))
    }
}
