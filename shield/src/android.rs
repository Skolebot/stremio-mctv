//! The way in on Android, and the way to `Tv.java`, where the player is.

use crate::{app, player};
use tvkit::android::{
    android_activity::AndroidApp,
    jni::{
        JNIEnv,
        objects::{JByteBuffer, JObject, JString},
        sys::{jint, jlong},
    },
};

#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    tvkit::android::begin(&android, "StremioTV");
    let _ = tracing::subscriber::set_global_default(ToLog);
    player::install(|words| tvkit::android::tell(&words));
    let home = android.internal_data_path().expect("Android gives every app a place");
    tvkit::android::run(android, |_| crate::begin(home));
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_stremiotv_Tv_said(mut env: JNIEnv, _: JObject, words: JString) {
    if let Ok(words) = env.get_string(&words) {
        app::said(&String::from(words));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_stremiotv_Tv_frame(env: JNIEnv, _: JObject, pixels: JByteBuffer, w: jint, h: jint) {
    let many = (w * h * 4) as usize;
    let (Ok(from), Ok(has)) = (env.get_direct_buffer_address(&pixels), env.get_direct_buffer_capacity(&pixels)) else { return };
    if has < many {
        return;
    }
    // SAFETY: Java filled at least `many` bytes and waits until this returns.
    let bytes = unsafe { std::slice::from_raw_parts(from, many) };
    app::frame(w as u32, h as u32, bytes.to_vec());
}

/// A single picture, drawn; `w` is 0 if it couldn't be.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_stremiotv_Tv_peeked(env: JNIEnv, _: JObject, pixels: JByteBuffer, w: jint, h: jint, id: jlong) {
    let many = (w * h * 4) as usize;
    let mut bytes = Vec::new();
    if many > 0
        && let (Ok(from), Ok(has)) = (env.get_direct_buffer_address(&pixels), env.get_direct_buffer_capacity(&pixels))
        && has >= many
    {
        // SAFETY: Java filled at least `many` bytes and waits until this returns.
        bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(from, many) });
    }
    let (w, h) = if bytes.is_empty() { (0, 0) } else { (w as u32, h as u32) };
    app::peeked(id as u64, w, h, bytes);
}

/// What the app says about itself, in Android's log.
struct ToLog;

impl tracing::Subscriber for ToLog {
    fn enabled(&self, about: &tracing::Metadata<'_>) -> bool {
        *about.level() <= tracing::Level::INFO && about.target().starts_with("stremio_tv")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Words(String);
        impl tracing::field::Visit for Words {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                use std::fmt::Write;
                let _ = if field.name() == "message" { write!(self.0, "{value:?} ") } else { write!(self.0, "{}={value:?} ", field.name()) };
            }
        }
        let mut words = Words(String::new());
        event.record(&mut words);
        let level = match *event.metadata().level() {
            tracing::Level::ERROR => log::Level::Error,
            tracing::Level::WARN => log::Level::Warn,
            _ => log::Level::Info,
        };
        log::log!(level, "{}", words.0);
    }
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
}
