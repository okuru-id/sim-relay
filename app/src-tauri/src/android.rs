//! JNI entry for `app.simrelay.Core`: lets RelayService run the relay without the UI
//! (after boot, or when Android restarts the sticky service in a fresh process).

use jni::{
    objects::{JObject, JString},
    JNIEnv,
};

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_simrelay_Core_startNative(mut env: JNIEnv, this: JObject, dir: JString) {
    let Ok(dir) = env.get_string(&dir).map(String::from) else { return };
    let relay = crate::relay::core(dir.into());
    if relay.notifier.get().is_some() {
        return;
    }
    let (Ok(vm), Ok(core)) = (env.get_java_vm(), env.new_global_ref(this)) else { return };
    let _ = relay.notifier.set(Box::new(move |method: &str, arg: Option<&str>| {
        if let Ok(mut env) = vm.attach_current_thread() {
            let res = match arg {
                None => env.call_method(core.as_obj(), method, "()V", &[]),
                Some(a) => match env.new_string(a) {
                    Ok(s) => env.call_method(core.as_obj(), method, "(Ljava/lang/String;)V", &[(&s).into()]),
                    Err(e) => Err(e),
                },
            };
            if res.is_err() {
                let _ = env.exception_clear();
            }
        }
    }));
}
