use crate::{android::Connection, Action};
use android_activity::AndroidApp;
use eframe::egui;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver},
    Arc,
};
use std::thread::{self, Thread};
use std::time::Duration;

pub struct MemoryWatch {
    stopped: Arc<AtomicBool>,
    worker: Thread,
    results: Receiver<Result<String, String>>,
}

impl MemoryWatch {
    pub fn start(
        app: AndroidApp,
        connection: Connection,
        game: String,
        ctx: egui::Context,
    ) -> Self {
        let (updates, results) = mpsc::channel();
        let stopped = Arc::new(AtomicBool::new(false));
        let cancelled = stopped.clone();
        let worker = thread::spawn(move || {
            while !cancelled.load(Ordering::Acquire) {
                let result = connection.request(&app, Action::AutoTrim(game.clone()));
                let failed = result.is_err();
                if cancelled.load(Ordering::Acquire) || updates.send(result).is_err() {
                    break;
                }
                ctx.request_repaint();
                if failed {
                    break;
                }
                thread::park_timeout(Duration::from_secs(90));
            }
        });
        Self {
            stopped,
            worker: worker.thread().clone(),
            results,
        }
    }

    pub fn update(&self) -> Option<Result<String, String>> {
        self.results.try_recv().ok()
    }
}

impl Drop for MemoryWatch {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.worker.unpark();
    }
}
