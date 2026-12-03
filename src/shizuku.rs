use crate::{device::Device, Action};
use android_activity::AndroidApp;
use jni::objects::{JObject, JObjectArray, JString};
use jni::{JNIEnv, JavaVM};

pub(crate) fn activity_call<T>(
    app: &AndroidApp,
    call: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> jni::errors::Result<T>,
) -> Result<T, String> {
    // NativeActivity owns these handles for the lifetime of the Rust application.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.map_err(|e| e.to_string())?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let result = env.with_local_frame(24, |env| call(env, &activity));
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.map_err(|e| format!("Shizuku: {e}"))
}

pub fn connect(app: &AndroidApp) -> Result<(), String> {
    activity_call(app, |env, activity| {
        env.call_method(activity, "connectShizuku", "()V", &[])?;
        Ok(())
    })
}

pub fn reconnect(app: &AndroidApp) {
    let _ = activity_call(app, |env, activity| {
        env.call_method(activity, "reconnectShizuku", "()V", &[])?;
        Ok(())
    });
}

pub fn state(app: &AndroidApp) -> i32 {
    activity_call(app, |env, activity| {
        env.call_method(activity, "shizukuState", "()I", &[])?.i()
    })
    .unwrap_or_default()
}

pub fn error(app: &AndroidApp) -> String {
    activity_call(app, |env, activity| {
        let value = JString::from(
            env.call_method(activity, "shizukuError", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        let text = env.get_string(&value)?.into();
        Ok(text)
    })
    .unwrap_or_else(|e| e)
}

pub fn request(app: &AndroidApp, action: Action) -> Result<String, String> {
    let backup = app
        .internal_data_path()
        .ok_or("Armazenamento interno indisponível.")?
        .join("shizuku-backup");
    std::fs::create_dir_all(&backup).map_err(|e| e.to_string())?;
    Device::new(backup, |args: &[&str]| {
        let (code, output) = activity_call(app, |env, activity| {
            let array =
                env.new_object_array(args.len() as i32, "java/lang/String", JObject::null())?;
            for (index, arg) in args.iter().enumerate() {
                let value = env.new_string(arg)?;
                env.set_object_array_element(&array, index as i32, value)?;
            }
            let reply = JObjectArray::from(
                env.call_method(
                    activity,
                    "runShizuku",
                    "([Ljava/lang/String;)[Ljava/lang/String;",
                    &[(&array).into()],
                )?
                .l()?,
            );
            let status = JString::from(env.get_object_array_element(&reply, 0)?);
            let output = JString::from(env.get_object_array_element(&reply, 1)?);
            let status = String::from(env.get_string(&status)?);
            let output = String::from(env.get_string(&output)?);
            Ok((status, output))
        })?;
        let output = output.trim().to_owned();
        if code != "0" || output.starts_with("Error:") || output.starts_with("Failure") {
            if output.is_empty() {
                Err(format!("Android retornou código {code}."))
            } else {
                Err(output)
            }
        } else {
            Ok(output)
        }
    })
    .perform(action)
}
