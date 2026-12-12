//! Calls between Rust and `RustBridge`, in `android/MainActivity.kt`, through JNI.
//!
//! Only the functions that Kotlin calls need `unsafe`, for `no_mangle`, so that JNI finds them by
//! name. Everything else uses them through the safe functions here.

use std::{path::{Path, PathBuf}, sync::{Mutex, OnceLock}};

use jni::{
    JNIEnv,
    JavaVM,
    errors::Result as JniResult,
    objects::{GlobalRef, JClass, JString, JValue},
};
use tokio::sync::oneshot;

/// What Kotlin gives Rust as the activity is created.
struct Bridge {
    vm: JavaVM,
    /// `RustBridge`, as threads that Kotlin didn't start can't find the app's classes by name.
    class: GlobalRef,
    /// The app's own directory, which only it can read.
    data_dir: PathBuf,
}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();
/// Where to send what the picker that's open picks.
static PICKED: Mutex<Option<oneshot::Sender<Option<PathBuf>>>> = Mutex::new(None);

/// Called by `RustBridge.attach` as the activity is created, before Rust's `main` runs. Only the
/// first call counts, as nothing it gives changes.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_dioxus_main_RustBridge_register(mut env: JNIEnv, class: JClass, data_dir: JString) {
    let bridge: JniResult<Bridge> = (|| Ok(Bridge {
        vm: env.get_java_vm()?,
        class: env.new_global_ref(&class)?,
        data_dir: PathBuf::from(String::from(env.get_string(&data_dir)?)),
    }))();
    match bridge {
        Ok(bridge) => {
            let _ = BRIDGE.set(bridge);
        },
        Err(error) => eprintln!("can't register the bridge: {error}"),
    }
}

/// Called by `RustBridge` with the path of what was picked, or null if nothing was.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_dioxus_main_RustBridge_picked(mut env: JNIEnv, _class: JClass, path: JString) {
    let path = (!path.is_null())
        .then(|| env.get_string(&path).ok())
        .flatten()
        .map(|path| PathBuf::from(String::from(path)));
    if let Some(sender) = PICKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take() {
        let _ = sender.send(path);
    }
}

/// The app's own directory, if Kotlin has given it.
pub fn data_dir() -> Option<&'static Path> {
    BRIDGE.get().map(|bridge| bridge.data_dir.as_path())
}

/// What a picker picks.
#[derive(Debug, Clone, Copy)]
pub enum Pick {
    Directory = 0,
    Image = 1,
}

/// Opens a picker, and waits for what's picked. A picker opened meanwhile replaces this one, which
/// then picks nothing.
pub async fn pick(pick: Pick) -> Option<PathBuf> {
    let (sender, picked) = oneshot::channel();
    *PICKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(sender);
    let opened = call(|env, class| {
        env.call_static_method(class, "pick", "(I)V", &[JValue::Int(pick as i32)])?;
        Ok(())
    });
    if let Err(error) = opened {
        eprintln!("can't open the picker: {error}");
        return None;
    }
    picked.await.ok().flatten()
}

/// Calls a static method of `RustBridge`, from any thread.
fn call(f: impl FnOnce(&mut JNIEnv, &JClass) -> JniResult<()>) -> Result<(), String> {
    let bridge = BRIDGE.get().ok_or("Kotlin hasn't registered the bridge")?;
    let mut env = bridge.vm.attach_current_thread().map_err(|error| error.to_string())?;
    let class: &JClass = bridge.class.as_obj().into();
    let result = f(&mut env, class);
    // Otherwise the next call through this thread fails.
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result.map_err(|error| error.to_string())
}
