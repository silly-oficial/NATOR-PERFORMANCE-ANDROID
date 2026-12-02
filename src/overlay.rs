//! The platform Looper owns the overlay view. A socket pair wakes it when a
//! new sample arrives, keeping all WindowManager and TextView calls on one thread.
use crate::{android::request, Action};
use android_activity::AndroidApp;
use eframe::egui;
use jni::{
    objects::{GlobalRef, JObject},
    JNIEnv, JavaVM,
};
use std::{
    ffi::{c_int, c_void},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[link(name = "android")]
extern "C" {
    fn ALooper_forThread() -> *mut c_void;
    fn ALooper_addFd(
        looper: *mut c_void,
        fd: c_int,
        ident: c_int,
        events: c_int,
        callback: unsafe extern "C" fn(c_int, c_int, *mut c_void) -> c_int,
        data: *mut c_void,
    ) -> c_int;
    fn ALooper_removeFd(looper: *mut c_void, fd: c_int) -> c_int;
}

enum Update {
    Label(String),
    Stop,
}

pub struct Overlay {
    cancelled: Arc<AtomicBool>,
    wake: UnixStream,
    updates: mpsc::Sender<Update>,
    errors: Receiver<String>,
}

impl Drop for Overlay {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.updates.send(Update::Stop);
        let _ = self.wake.write_all(&[1]);
    }
}

impl Overlay {
    pub fn start(
        app: &AndroidApp,
        token: &str,
        game: &str,
        ctx: egui::Context,
    ) -> Result<Option<Self>, Box<dyn std::error::Error>> {
        // android-activity retains the VM and NativeActivity handles.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
        let mut env = vm.attach_current_thread()?;
        let granted = env
            .call_static_method(
                "android/provider/Settings",
                "canDrawOverlays",
                "(Landroid/content/Context;)Z",
                &[(&activity).into()],
            )?
            .z()?;
        if !granted {
            let action = env.new_string("android.settings.action.MANAGE_OVERLAY_PERMISSION")?;
            let intent = env.new_object(
                "android/content/Intent",
                "(Ljava/lang/String;)V",
                &[(&action).into()],
            )?;
            env.call_method(
                &activity,
                "startActivity",
                "(Landroid/content/Intent;)V",
                &[(&intent).into()],
            )?;
            return Ok(None);
        }
        let application = env
            .call_method(
                &activity,
                "getApplicationContext",
                "()Landroid/content/Context;",
                &[],
            )?
            .l()?;
        let application = env.new_global_ref(application)?;
        drop(env);
        let reader_writer = UnixStream::pair()?;
        let (reader, writer) = reader_writer;
        writer.set_nonblocking(true)?;
        let mut sample_wake = writer.try_clone()?;
        let (updates, pending) = mpsc::channel();
        let (error_tx, errors) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let sample_updates = updates.clone();
        let sample_cancelled = cancelled.clone();
        let token = token.trim().to_ascii_lowercase();
        let game = game.to_owned();

        std::thread::spawn(move || {
            if let Err(error) = show(vm, application, reader, pending) {
                let _ = error_tx.send(error);
                ctx.request_repaint();
            }
        });
        std::thread::spawn(move || {
            let mut previous = None;
            let mut last_changed = Instant::now();
            while !sample_cancelled.load(Ordering::Acquire) {
                let result = request(&token, Action::Sample(game.clone()));
                let label = match result {
                    Ok(sample) => match sample.split_once(' ') {
                        Some((timestamp, fps)) => {
                            if previous.as_deref() != Some(timestamp) {
                                previous = Some(timestamp.to_owned());
                                last_changed = Instant::now();
                            }
                            if last_changed.elapsed() > Duration::from_secs(3) {
                                "FPS: sem quadros novos".into()
                            } else {
                                format!("FPS: {fps}")
                            }
                        }
                        None => "FPS: sem dados".into(),
                    },
                    Err(_) => "FPS: indisponível".into(),
                };
                if sample_cancelled.load(Ordering::Acquire)
                    || sample_updates.send(Update::Label(label)).is_err()
                {
                    break;
                }
                let _ = sample_wake.write_all(&[1]);
                std::thread::sleep(Duration::from_millis(1100));
            }
        });
        Ok(Some(Self {
            cancelled,
            wake: writer,
            updates,
            errors,
        }))
    }

    pub fn error(&self) -> Option<String> {
        self.errors.try_recv().ok()
    }
}

struct Window<'local> {
    vm: JavaVM,
    reader: UnixStream,
    pending: Receiver<Update>,
    view: JObject<'local>,
    manager: JObject<'local>,
    looper: JObject<'local>,
    error: Mutex<Option<String>>,
}

fn show(
    vm: JavaVM,
    application: GlobalRef,
    reader: UnixStream,
    pending: Receiver<Update>,
) -> Result<(), String> {
    let callback_vm =
        unsafe { JavaVM::from_raw(vm.get_java_vm_pointer()) }.map_err(|e| e.to_string())?;
    let mut env = vm.attach_current_thread().map_err(|e| e.to_string())?;
    let show = || -> Result<(), Box<dyn std::error::Error>> {
        env.call_static_method("android/os/Looper", "prepare", "()V", &[])?;
        let looper = env
            .call_static_method(
                "android/os/Looper",
                "myLooper",
                "()Landroid/os/Looper;",
                &[],
            )?
            .l()?;
        let key = env.new_string("window")?;
        let manager = env
            .call_method(
                application.as_obj(),
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&key).into()],
            )?
            .l()?;
        let view = env.new_object(
            "android/widget/TextView",
            "(Landroid/content/Context;)V",
            &[application.as_obj().into()],
        )?;
        set_label(&mut env, &view, "FPS: medindo…")?;
        env.call_method(&view, "setTextSize", "(F)V", &[14.0_f32.into()])?;
        env.call_method(
            &view,
            "setTextColor",
            "(I)V",
            &[(0xff92eafa_u32 as i32).into()],
        )?;
        env.call_method(
            &view,
            "setPadding",
            "(IIII)V",
            &[20.into(), 12.into(), 20.into(), 12.into()],
        )?;
        let bg = env.new_object("android/graphics/drawable/GradientDrawable", "()V", &[])?;
        env.call_method(&bg, "setColor", "(I)V", &[(0xeb151d23_u32 as i32).into()])?;
        env.call_method(&bg, "setCornerRadius", "(F)V", &[20.0_f32.into()])?;
        env.call_method(
            &bg,
            "setStroke",
            "(II)V",
            &[1.into(), (0xff407986_u32 as i32).into()],
        )?;
        env.call_method(
            &view,
            "setBackground",
            "(Landroid/graphics/drawable/Drawable;)V",
            &[(&bg).into()],
        )?;
        // WRAP_CONTENT, TYPE_APPLICATION_OVERLAY, NOT_FOCUSABLE | NOT_TOUCHABLE, TRANSLUCENT.
        let params = env.new_object(
            "android/view/WindowManager$LayoutParams",
            "(IIIII)V",
            &[
                (-2).into(),
                (-2).into(),
                2038.into(),
                24.into(),
                (-3).into(),
            ],
        )?;
        env.set_field(&params, "gravity", "I", 53.into())?; // TOP | RIGHT
        env.set_field(&params, "alpha", "F", 0.78_f32.into())?; // compatible with Android's touch-obscuring limit
        env.set_field(&params, "x", "I", 14.into())?;
        env.set_field(&params, "y", "I", 14.into())?;
        let native_looper = unsafe { ALooper_forThread() };
        if native_looper.is_null() {
            return Err("Looper nativo indisponível".into());
        }
        let mut window = Window {
            vm: callback_vm,
            reader,
            pending,
            view,
            manager,
            looper,
            error: Mutex::new(None),
        };
        let fd = window.reader.as_raw_fd();
        let ptr = (&mut window as *mut Window<'_>).cast();
        if unsafe { ALooper_addFd(native_looper, fd, -2, 1, wake_up, ptr) } != 1 {
            return Err("Não foi possível registrar o contador no Android".into());
        }

        let outcome = env.call_method(
            &window.manager,
            "addView",
            "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V",
            &[(&window.view).into(), (&params).into()],
        );
        let outcome = match outcome {
            Ok(_) => {
                let result = env.call_static_method("android/os/Looper", "loop", "()V", &[]);
                if env.exception_check().unwrap_or(false) {
                    let _ = env.exception_clear();
                }
                let remove = env.call_method(
                    &window.manager,
                    "removeViewImmediate",
                    "(Landroid/view/View;)V",
                    &[(&window.view).into()],
                );
                result.and(remove)
            }
            Err(error) => Err(error),
        };
        unsafe {
            ALooper_removeFd(native_looper, fd);
        }
        if let Some(error) = window.error.lock().expect("overlay error").take() {
            return Err(error.into());
        }
        outcome?;
        Ok(())
    };
    let result = show();
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
    }
    result.map_err(|e| format!("Não foi possível mostrar o FPS: {e}"))
}

fn set_label(env: &mut JNIEnv<'_>, view: &JObject<'_>, value: &str) -> jni::errors::Result<()> {
    let text = env.new_string(value)?;
    env.call_method(
        view,
        "setText",
        "(Ljava/lang/CharSequence;)V",
        &[(&text).into()],
    )?;
    env.delete_local_ref(text)?;
    Ok(())
}

unsafe extern "C" fn wake_up(_: c_int, _: c_int, data: *mut c_void) -> c_int {
    // ALooper dispatches on the same thread running show(). Registration is
    // removed before Window drops and the callback never crosses threads.
    let window = unsafe { &mut *data.cast::<Window<'_>>() };
    let mut bytes = [0; 64];
    let _ = window.reader.read(&mut bytes);
    let Ok(mut env) = window.vm.attach_current_thread() else {
        return 0;
    };
    for update in window.pending.try_iter() {
        match update {
            Update::Label(label) => {
                if let Err(error) = set_label(&mut env, &window.view, &label) {
                    let _ = env.exception_clear();
                    *window.error.lock().expect("overlay error") = Some(error.to_string());
                    let _ = env.call_method(&window.looper, "quit", "()V", &[]);
                    return 0;
                }
            }
            Update::Stop => {
                let _ = env.call_method(&window.looper, "quit", "()V", &[]);
                return 0;
            }
        }
    }
    1
}
