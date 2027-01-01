//! What Android does differently: permissions, its cameras, and staying alive
//! in the background. The other half is `Native.kt`.

use anyhow::{Context, Result, anyhow};
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::{JNIEnv, JavaVM};
use spacetime_identity::{Account, Address, read_ring};
use spacetime_session::{CameraName, CameraSystem, Studio};
use std::io::{PipeReader, PipeWriter};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::path::Path;
use std::sync::{LazyLock, OnceLock};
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

/// Called before the app starts. The network and audio libraries find Android
/// through `ndk_context`, which Tao fills in, before there's a window. It can only
/// be done once: doing it here as well would end the app.
#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_init(env: JNIEnv, native: JClass) {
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
        Ok::<_, jni::errors::Error>(Java { vm, native })
    })();
    match kept {
        Ok(java) => drop(JAVA.set(java)),
        Err(e) => log::error!("starting up: {e}"),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_permissionsAnswered(_: JNIEnv, _: JClass) {
    answered().send_replace(true);
}

/// Where this phone can be woken, once Google has said.
static ADDRESS: LazyLock<watch::Sender<Option<String>>> = LazyLock::new(Default::default);
/// The call that was answered from outside the app.
static ANSWER: LazyLock<watch::Sender<Option<String>>> = LazyLock::new(Default::default);

fn put(env: &mut JNIEnv, text: &JString, into: &watch::Sender<Option<String>>) {
    match env.get_string(text) {
        Ok(text) => drop(into.send_replace(Some(text.into()))),
        Err(e) => log::error!("hearing from Android: {e}"),
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_address(mut env: JNIEnv, _: JClass, to: JString) {
    put(&mut env, &to, &ADDRESS);
}

#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_answer(mut env: JNIEnv, _: JClass, call: JString) {
    put(&mut env, &call, &ANSWER);
}

/// Works without the app having started, which it hasn't when a ring wakes it.
#[unsafe(no_mangle)]
extern "system" fn Java_com_spacetime_app_Native_readRing<'a>(
    mut env: JNIEnv<'a>,
    _: JClass<'a>,
    dir: JString<'a>,
    sealed: JString<'a>,
) -> JObject<'a> {
    let read = (|| {
        let (dir, sealed): (String, String) = (
            env.get_string(&dir)?.into(),
            env.get_string(&sealed)?.into(),
        );
        let rung = read_ring(&Path::new(&dir).join(crate::IDENTITY), &sealed)?;
        let what = if rung.stop { "stop" } else { "ring" };
        let text = env.new_string(format!("{}\n{what}\n{}", rung.call, rung.name))?;
        anyhow::Ok(text.into())
    })();
    read.unwrap_or_else(|e| {
        log::warn!("a ring that isn't one: {e:#}");
        JObject::null()
    })
}

/// Ask for an address to be woken at, or for a new one, so that whoever knew the
/// last can't use it.
pub fn find_address(fresh: bool) {
    let asked = with_java(|env, native| {
        env.call_static_method(native, "findAddress", "(Z)V", &[JValue::from(fresh)])
            .map(drop)
    });
    if let Err(e) = asked {
        log::warn!("asking where to be woken: {e:#}");
    }
}

/// Whether the app is in front of someone.
pub fn on_screen() -> bool {
    let on = with_java(|env, native| env.call_static_method(native, "onScreen", "()Z", &[])?.z());
    on.unwrap_or(true)
}

/// Tell friends where to wake this phone, and answer calls that were answered
/// from outside the app.
pub async fn follow_calls(studio: Studio, account: Account) {
    let (mut views, mut address, mut answer) =
        (account.watch(), ADDRESS.subscribe(), ANSWER.subscribe());
    let mut asked = false;
    loop {
        let view = views.borrow_and_update().clone();
        if view.current {
            // Not before there is anyone to be called.
            if !asked && !view.friends.is_empty() {
                asked = true;
                find_address(false);
            }
            let address = address.borrow_and_update().clone().map(Address::Google);
            if address.is_some()
                && let Err(e) = account.set_address(address)
            {
                log::warn!("saying where to be woken: {e:#}");
            }
        }
        let wanted = answer.borrow_and_update().clone();
        if let Some(call) = wanted
            && view.ringing.iter().any(|r| r.call == call)
        {
            ANSWER.send_replace(None);
            let name = account.name().unwrap_or_else(|| "Guest".into());
            if let Err(e) = crate::take_call(&studio, &account, &call, Some(name)).await {
                log::error!("answering: {e}");
            }
        }
        let changed = tokio::select! {
            changed = views.changed() => changed,
            changed = address.changed() => changed,
            changed = answer.changed() => changed,
        };
        if changed.is_err() {
            return;
        }
    }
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

/// Open Android's installer for the package at `path`.
pub fn install(path: &str) -> Result<()> {
    with_java(|env, native| {
        let path = env.new_string(path)?;
        env.call_static_method(
            native,
            "install",
            "(Ljava/lang/String;)V",
            &[JValue::from(&path)],
        )
        .map(drop)
    })
}

/// Open a link in the browser.
pub fn open(url: &str) -> Result<()> {
    with_java(|env, native| {
        let url = env.new_string(url)?;
        env.call_static_method(
            native,
            "open",
            "(Ljava/lang/String;)V",
            &[JValue::from(&url)],
        )
        .map(drop)
    })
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
