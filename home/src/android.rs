//! The way in on Android, and what `Home.java` says.

use crate::app;
use tvkit::android::{
    android_activity::AndroidApp,
    jni::{
        JNIEnv,
        objects::{JByteBuffer, JObject, JString},
        sys::jint,
    },
};

#[unsafe(no_mangle)]
fn android_main(android: AndroidApp) {
    tvkit::android::begin(&android, "TvHome");
    let folder = android.internal_data_path().expect("Android gives every app a place");
    app::install(folder, |words| tvkit::android::tell(&words));
    tvkit::android::run(android, |_| Box::new(app::Home::new()));
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_tvhome_Home_said(mut env: JNIEnv, _: JObject, words: JString) {
    if let Ok(words) = env.get_string(&words) {
        app::said(&String::from(words));
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_skolebot_tvhome_Home_picture(mut env: JNIEnv, _: JObject, key: JString, pixels: JByteBuffer, w: jint, h: jint) {
    let many = (w * h * 4) as usize;
    let Ok(key) = env.get_string(&key).map(String::from) else { return };
    let (Ok(from), Ok(has)) = (env.get_direct_buffer_address(&pixels), env.get_direct_buffer_capacity(&pixels)) else { return };
    if has >= many {
        // SAFETY: Java filled at least `many` bytes and waits until this returns.
        app::picture(key, w as u32, h as u32, unsafe { std::slice::from_raw_parts(from, many) }.to_vec());
    }
}
