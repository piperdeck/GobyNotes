//! Android only: the certificate verifier (`rustls-platform-verifier`) asks Android's own trust store, through JNI, so it
//! needs the app's context before the first connection. The app calls `Tls.init(context)` at startup
//! (apps/android `sync/Tls.kt`), having loaded this library with `System.loadLibrary` so the JNI function is found.

use jni::JNIEnv;
use jni::objects::{JClass, JObject};

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_stickler_android_sync_Tls_init(mut env: JNIEnv, _class: JClass, context: JObject) {
    if let Err(e) = rustls_platform_verifier::android::init_with_env(&mut env, context) {
        eprintln!("Stickler: the certificate verifier couldn't start: {e}");
    }
}
