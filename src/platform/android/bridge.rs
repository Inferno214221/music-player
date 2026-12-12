//! Calls between Rust and `RustBridge`, in `android/MainActivity.kt`, through JNI.
//!
//! Only the functions that Kotlin calls need `unsafe`, for `no_mangle`, so that JNI finds them by
//! name. Everything else uses what they're given through the safe functions here.

use std::{path::{Path, PathBuf}, sync::OnceLock};

use jni::{JNIEnv, objects::{JClass, JString}};

/// The app's own directory, which only it can read.
static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Called by `RustBridge.attach` as the activity is created, before Rust's `main` runs. Only the first
/// call counts, as nothing it gives changes.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_dioxus_main_RustBridge_register(mut env: JNIEnv, _class: JClass, data_dir: JString) {
    match env.get_string(&data_dir) {
        Ok(data_dir) => {
            let _ = DATA_DIR.set(PathBuf::from(String::from(data_dir)));
        },
        Err(error) => eprintln!("can't register the bridge: {error}"),
    }
}

/// The app's own directory, if Kotlin has given it.
pub fn data_dir() -> Option<&'static Path> {
    DATA_DIR.get().map(PathBuf::as_path)
}
