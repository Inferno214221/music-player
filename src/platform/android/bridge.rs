//! Calls between Rust and `RustBridge`, in `android/MainActivity.kt`, through JNI.
//!
//! Only the functions that Kotlin calls need `unsafe`, for `no_mangle`, so that JNI finds them by
//! name. Everything else uses them through the safe functions here.

use std::{path::{Path, PathBuf}, sync::{Mutex, MutexGuard, OnceLock}, time::Duration};

use jni::{
    JNIEnv,
    JavaVM,
    errors::Result as JniResult,
    objects::{GlobalRef, JClass, JObject, JString, JValue},
    sys::jlong,
};
use tokio::sync::{mpsc, oneshot};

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
/// Where to send what the MediaSession is asked to do.
static MEDIA_ACTIONS: Mutex<Option<mpsc::UnboundedSender<MediaAction>>> = Mutex::new(None);
/// Where to send presses of Back.
static BACK_PRESSES: Mutex<Option<mpsc::UnboundedSender<()>>> = Mutex::new(None);

/// Locks one of the senders above, which are only ever taken or replaced while locked, so a
/// poisoned lock means a bug. The panic is passed on, which aborts the app if Kotlin called in.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a sender's lock is never held while panicking")
}

/// Something that the MediaSession was asked to do, by the notification, the lock screen or a
/// Bluetooth device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaAction {
    Play,
    Pause,
    Next,
    Previous,
    Stop,
    Seek(Duration),
}

impl MediaAction {
    fn parse(action: &str, position: jlong) -> Option<Self> {
        match action {
            "play" => Some(MediaAction::Play),
            "pause" => Some(MediaAction::Pause),
            "next" => Some(MediaAction::Next),
            "previous" => Some(MediaAction::Previous),
            "stop" => Some(MediaAction::Stop),
            "seek" => Some(MediaAction::Seek(Duration::from_millis(position.try_into().unwrap_or(0)))),
            _ => None,
        }
    }
}

/// What the media notification shows, as the MediaSession does.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlaying<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    pub duration: Duration,
    pub position: Duration,
    pub playing: bool,
}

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
    if let Some(sender) = lock(&PICKED).take() {
        let _ = sender.send(path);
    }
}

/// Called by the MediaSession with "play", "pause", "next", "previous", "stop", or "seek", with the
/// position to seek to, in milliseconds.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_dioxus_main_RustBridge_onMediaAction(
    mut env: JNIEnv,
    _class: JClass,
    action: JString,
    position: jlong,
) {
    let Ok(action) = env.get_string(&action) else { return };
    let Some(action) = MediaAction::parse(&String::from(action), position) else { return };
    if let Some(sender) = &*lock(&MEDIA_ACTIONS) {
        let _ = sender.send(action);
    }
}

/// What the MediaSession is asked to do from now on, replacing whatever received it before.
pub fn media_actions() -> mpsc::UnboundedReceiver<MediaAction> {
    let (sender, received) = mpsc::unbounded_channel();
    *lock(&MEDIA_ACTIONS) = Some(sender);
    received
}

/// Called by the activity whenever Back is pressed, or the Back gesture made, which the app handles
/// rather than closing.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_dioxus_main_RustBridge_onBack(_env: JNIEnv, _class: JClass) {
    if let Some(sender) = &*lock(&BACK_PRESSES) {
        let _ = sender.send(());
    }
}

/// Each press of Back from now on, replacing whatever received them before.
pub fn back_presses() -> mpsc::UnboundedReceiver<()> {
    let (sender, received) = mpsc::unbounded_channel();
    *lock(&BACK_PRESSES) = Some(sender);
    received
}

/// Shows what's playing in the media notification, starting the service that plays in the
/// background if it isn't running, or stops it if nothing is.
pub fn show(playing: Option<&NowPlaying>) -> Result<(), String> {
    call(|env, class| {
        let Some(playing) = playing else {
            env.call_static_method(class, "stop", "()V", &[])?;
            return Ok(());
        };
        let (title, artist, album) =
            (env.new_string(playing.title)?, env.new_string(playing.artist)?, env.new_string(playing.album)?);
        let millis = |duration: Duration| jlong::try_from(duration.as_millis()).unwrap_or(jlong::MAX);
        let args = [
            JValue::Object(&title),
            JValue::Object(&artist),
            JValue::Object(&album),
            JValue::Long(millis(playing.duration)),
            JValue::Long(millis(playing.position)),
            JValue::Bool(playing.playing.into()),
        ];
        let signature = "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;JJZ)V";
        env.call_static_method(class, "update", signature, &args)?;
        Ok(())
    })
}

/// Shows an image, from its file's bytes, as the cover in the media notification, or none.
pub fn show_cover(image: Option<&[u8]>) -> Result<(), String> {
    call(|env, class| {
        let bytes = match image {
            Some(image) => JObject::from(env.byte_array_from_slice(image)?),
            None => JObject::null(),
        };
        env.call_static_method(class, "setCover", "([B)V", &[JValue::Object(&bytes)])?;
        Ok(())
    })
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
    *lock(&PICKED) = Some(sender);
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

/// Posts a notification, at `level`, which is 0 for information, 1 for warnings and 2 for errors,
/// failing if notifications aren't allowed.
pub fn notify(level: i32, summary: &str, body: Option<&str>) -> Result<(), String> {
    let posted = call(|env, class| {
        let summary = env.new_string(summary)?;
        let body = match body {
            Some(body) => JObject::from(env.new_string(body)?),
            None => JObject::null(),
        };
        let args = [JValue::Int(level), JValue::Object(&summary), JValue::Object(&body)];
        env.call_static_method(class, "notify", "(ILjava/lang/String;Ljava/lang/String;)Z", &args)?.z()
    })?;
    posted.then_some(()).ok_or_else(|| "notifications aren't allowed".to_owned())
}

/// How serious a line in Android's log is, as `android.util.Log` numbers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogPriority {
    Debug = 3,
    Info = 4,
    Warn = 5,
    Error = 6,
}

/// Writes a line to Android's log, which `adb logcat` shows, under the app's tag. Android's own
/// class is found by name, as framework classes can be from any thread.
pub fn log(priority: LogPriority, message: &str) -> Result<(), String> {
    const TAG: &str = "music-player";
    call(|env, _| {
        let (tag, message) = (env.new_string(TAG)?, env.new_string(message)?);
        let args = [JValue::Int(priority as i32), JValue::Object(&tag), JValue::Object(&message)];
        let signature = "(ILjava/lang/String;Ljava/lang/String;)I";
        env.call_static_method("android/util/Log", "println", signature, &args)?;
        Ok(())
    })
}

/// Calls a static method of `RustBridge`, from any thread.
fn call<T>(f: impl FnOnce(&mut JNIEnv, &JClass) -> JniResult<T>) -> Result<T, String> {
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
