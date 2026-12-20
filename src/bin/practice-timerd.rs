//! The daemon: no window, only a tray icon. Starts at login and keeps listening.
#![windows_subsystem = "windows"]

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;

use practice_timer::recorder::{self, Shared};
use practice_timer::{lang, store, tray};

fn main() {
    let dir = store::data_dir();
    // A second instance would count everything twice
    let Some(_lock) = store::acquire_lock(&dir) else { return };
    lang::init(&store::load_config(&dir).language);

    let shared = Shared::default();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = thread::spawn({
        let (dir, shared, stop) = (dir.clone(), shared.clone(), stop.clone());
        move || recorder::run(&dir, &shared, &stop)
    });
    tray::run(&dir, shared, stop, worker);
}
