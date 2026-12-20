//! The statistics window: a calendar and charts drawn by `gui.html`.
#![windows_subsystem = "windows"]

use std::path::Path;
use std::ptr::null;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate, NaiveDateTime};
use practice_timer::{lang, store, tr, tray};
use serde_json::{json, Value};
use tao::dpi::LogicalSize;
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::platform::windows::WindowBuilderExtWindows;
use tao::window::{Icon, Theme, WindowBuilder};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SetForegroundWindow, ShowWindow, SW_RESTORE,
};
use wry::{WebContext, WebViewBuilder};

const WINDOW_CLASS: &str = "GuitarPracticeTimerStats";
const REFRESH: Duration = Duration::from_secs(5);

/// What `render` in gui.html takes.
fn page_data(segments: &[(NaiveDateTime, NaiveDateTime)], pause: f64, today: NaiveDate) -> Value {
    let sessions = store::merge_pauses(segments, pause);
    let hours = store::hourly_totals(&sessions);
    let days: Vec<_> = store::daily_totals(&sessions).into_iter().map(|(d, (s, n))| (d.to_string(), s, n)).collect();
    json!({ "locale": tr!("en", "zh-CN", "ja"), "today": today.to_string(), "days": days, "hours": hours })
}

fn title() -> &'static str {
    tr!("Guitar practice", "吉他练习", "ギター練習")
}

fn load(dir: &Path) -> Value {
    let cfg = store::load_config(dir);
    // It can be changed from the tray menu while the window is open
    lang::init(&cfg.language);
    let segments = store::segments_with(dir, store::read_open(&dir.join(store::OPEN_FILE)));
    page_data(&segments, cfg.pause_seconds, Local::now().date_naive())
}

/// Brings the window of an already running instance to the front.
fn focus_existing() -> bool {
    unsafe {
        let hwnd = FindWindowW(tray::wide(WINDOW_CLASS).as_ptr(), null());
        if hwnd.is_null() {
            return false;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        }
        SetForegroundWindow(hwnd);
        true
    }
}

fn icon() -> Option<Icon> {
    const SIZE: usize = 64;
    let (r, g, b) = tray::PLAYING_RGB;
    let rgba = tray::render_icon(SIZE, tray::PLAYING_RGB).chunks(4).flat_map(|px| [r, g, b, px[3]]).collect();
    Icon::from_rgba(rgba, SIZE as u32, SIZE as u32).ok()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if focus_existing() {
        return Ok(());
    }
    let dir = store::data_dir();
    lang::init(&store::load_config(&dir).language);

    let event_loop = EventLoop::new();
    let window = WindowBuilder::new()
        .with_title(title())
        .with_window_classname(WINDOW_CLASS)
        .with_window_icon(icon())
        .with_inner_size(LogicalSize::new(950.0, 680.0))
        .with_min_inner_size(LogicalSize::new(950.0, 400.0))
        .build(&event_loop)?;

    let mut shown = load(&dir);
    // Matches the page, so opening the window does not flash white in dark mode
    let background = if window.theme() == Theme::Dark { 0x19 } else { 0xff };
    let mut context = WebContext::new(Some(dir.join("webview")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color((background, background, background, 255))
        .with_html(include_str!("../gui.html").replace("__DATA__", &shown.to_string()))
        .build(&window)?;

    event_loop.run(move |event, _, control_flow| match event {
        Event::NewEvents(StartCause::Init | StartCause::ResumeTimeReached { .. }) => {
            let data = load(&dir);
            if data != shown {
                let _ = webview.evaluate_script(&format!("render({data})"));
                window.set_title(title());
                shown = data;
            }
            *control_flow = ControlFlow::WaitUntil(Instant::now() + REFRESH);
        }
        Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
        _ => {}
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_data_merges_pauses_and_splits_days() {
        let at = |d, h, m| NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap();
        let segments = [(at(5, 23, 50), at(5, 23, 59)), (at(6, 0, 0), at(6, 0, 10))];
        let data = page_data(&segments, 120.0, at(6, 0, 0).date());
        assert_eq!(data["today"], "2026-12-06");
        assert_eq!(data["days"], json!([["2026-12-05", 600.0, 1], ["2026-12-06", 600.0, 0]]));
        assert_eq!((&data["hours"][23], &data["hours"][0]), (&json!(600.0), &json!(600.0)));
    }
}
