//! The way in on Android, and the way to `Tv.java`, where the player is.

use crate::{app, player};
use i_slint_backend_android_activity::{AndroidApp, AndroidPlatform};
use jni::{
    JNIEnv, JavaVM,
    objects::{JByteBuffer, JObject, JString, JValue},
    sys::jint,
};
use slint::{ComponentHandle, Rgba8Pixel, SharedPixelBuffer};

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(
        android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("StremioTV"),
    );
    let _ = tracing::subscriber::set_global_default(ToLog);
    std::panic::set_hook(Box::new(|info| log::error!("it fell over: {info}")));

    let home = app.internal_data_path().expect("Android gives every app a place");
    // SAFETY: both pointers are Android's own and live as long as the activity.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.expect("there is a Java machine");
    let activity = {
        let env = vm.attach_current_thread_permanently().expect("this thread can talk to Java");
        env.new_global_ref(unsafe { JObject::from_raw(app.activity_as_ptr().cast()) }).expect("the activity is there")
    };
    player::install(move |words| {
        let told = vm.attach_current_thread_permanently().and_then(|mut env| {
            let words = env.new_string(words)?;
            env.call_method(&activity, "told", "(Ljava/lang/String;)V", &[JValue::Object(&words)])?;
            env.delete_local_ref(words)
        });
        if let Err(error) = told {
            log::error!("Java didn't hear that: {error}");
        }
    });
    slint::platform::set_platform(Box::new(AndroidPlatform::new(app))).expect("nobody else set one");
    match crate::run(home) {
        Ok(ui) => {
            if let Err(error) = ui.run() {
                log::error!("the screen stopped: {error}");
            }
        }
        Err(error) => log::error!("no screen: {error}"),
    }
    // Android keeps the program for the next time; what is static here is only made once.
    std::process::exit(0);
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_stremiotv_Tv_said(mut env: JNIEnv, _: JObject, words: JString) {
    if let Ok(words) = env.get_string(&words) {
        app::said(&String::from(words));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_stremiotv_Tv_frame(env: JNIEnv, _: JObject, pixels: JByteBuffer, w: jint, h: jint) {
    let (w, h) = (w as u32, h as u32);
    let many = (w * h * 4) as usize;
    let (Ok(from), Ok(has)) = (env.get_direct_buffer_address(&pixels), env.get_direct_buffer_capacity(&pixels)) else { return };
    if has < many {
        return;
    }
    // SAFETY: Java filled at least `many` bytes and waits until this returns.
    let bytes = unsafe { std::slice::from_raw_parts(from, many) };
    app::frame(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(bytes, w, h));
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
