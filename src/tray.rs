//! Tray icon: changes colour while playing, shows today's total on hover and a
//! statistics menu on click.

use std::cell::RefCell;
use std::ffi::c_void;
use std::iter::once;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{copy_nonoverlapping, null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::recorder::{Shared, Status};
use crate::store::{self, fmt};
use crate::{backup, lang, take, tr};

const WINDOW_CLASS: &str = "GuitarPracticeTimerTray";
const WM_TRAY: u32 = WM_APP + 1;
const ICON_ID: u32 = 1;
const TIMER_ID: usize = 1;
const REFRESH_MS: u32 = 2000;

const ID_DETAILS: usize = 100;
const ID_FOLDER: usize = 101;
const ID_EXIT: usize = 102;
const ID_SETUP: usize = 103;
const ID_SHARE: usize = 104;
const ID_RECORD: usize = 105;
const ID_MARK: usize = 106;
const ID_RECORDINGS: usize = 107;
const ID_CAMERA: usize = 108;
/// Plus the index into `LANGUAGES`
const ID_LANGUAGE: usize = 200;

/// Config value and menu text; the text of "auto" is translated
const LANGUAGES: [(&str, &str); 4] = [("auto", ""), ("en", "English"), ("zh", "简体中文"), ("ja", "日本語")];

const IDLE_RGB: (u8, u8, u8) = (0x9A, 0xA0, 0xA6);
pub const PLAYING_RGB: (u8, u8, u8) = (0xF5, 0x9E, 0x0B);

// ---------- Plain logic, no Win32 ----------

pub struct Summary {
    pub today: f64,
    pub week: f64,
    pub total: f64,
    pub day_count: usize,
    /// The most recent days with practice, newest first
    pub recent: Vec<(NaiveDate, f64)>,
}

/// `pause` is the longest break, in seconds, that still counts as practice.
pub fn summarize(segments: &[(NaiveDateTime, NaiveDateTime)], pause: f64, today: NaiveDate) -> Summary {
    let days = store::daily_totals(&store::merge_pauses(segments, pause));
    Summary {
        today: days.get(&today).map_or(0.0, |v| v.0),
        week: days.iter().filter(|(d, _)| (today - **d).num_days() < 7).map(|(_, v)| v.0).sum(),
        total: days.values().map(|v| v.0).sum(),
        day_count: days.len(),
        recent: days.iter().rev().take(7).map(|(d, v)| (*d, v.0)).collect(),
    }
}

pub fn state_label(status: &Status, now: f64) -> &'static str {
    if !status.configured {
        tr!("not set up", "未设置", "未設定")
    } else if !status.device_ok {
        tr!("audio device not found", "未找到声卡", "デバイスが見つかりません")
    } else if status.record_error.is_some() {
        tr!("cannot record audio", "无法录音", "録音できません")
    } else if status.take.as_ref().is_some_and(|t| t.end.is_none()) {
        tr!("recording", "录音中", "録音中")
    } else if status.playing(now) {
        tr!("playing", "弹奏中", "演奏中")
    } else {
        tr!("idle", "待机", "待機中")
    }
}

fn weekday_name(day: NaiveDate) -> &'static str {
    const EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    const ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
    const JA: [&str; 7] = ["月", "火", "水", "木", "金", "土", "日"];
    let index = day.weekday().num_days_from_monday() as usize;
    tr!(EN[index], ZH[index], JA[index])
}

/// The statistics rows at the top of the menu. `None` is a separator; text
/// after a tab is right-aligned by the menu.
pub fn menu_lines(summary: &Summary, state: &str) -> Vec<Option<String>> {
    let (today, week, total) = (fmt(summary.today), fmt(summary.week), fmt(summary.total));
    let days = summary.day_count;
    let unit = if days == 1 { "day" } else { "days" };
    let mut lines = vec![
        Some(tr!(
            format!("Today ({state})\t{today}"),
            format!("今天（{state}）\t{today}"),
            format!("今日（{state}）\t{today}")
        )),
        Some(tr!(format!("Last 7 days\t{week}"), format!("最近 7 天\t{week}"), format!("直近 7 日\t{week}"))),
        Some(tr!(
            format!("Total ({days} {unit})\t{total}"),
            format!("累计（{days} 天）\t{total}"),
            format!("累計（{days} 日）\t{total}")
        )),
    ];
    if !summary.recent.is_empty() {
        lines.push(None);
        for (day, seconds) in &summary.recent {
            lines.push(Some(format!("{} {}\t{}", day.format("%m-%d"), weekday_name(*day), fmt(*seconds))));
        }
    }
    lines
}

pub fn tooltip(today_seconds: f64, state: &str) -> String {
    let s = today_seconds.round() as u64;
    let time = format!("{}:{:02}", s / 3600, s % 3600 / 60);
    tr!(
        format!("Guitar practice · today {time} · {state}"),
        format!("吉他练习 · 今天 {time} · {state}"),
        format!("ギター練習 · 今日 {time} · {state}")
    )
}

/// Draws a guitar pick (a Reuleaux triangle pointing down) as top-down,
/// premultiplied BGRA pixels.
pub fn render_icon(size: usize, rgb: (u8, u8, u8)) -> Vec<u8> {
    const SUB: usize = 4;
    let s = size as f64;
    let side = s * 0.94;
    let margin = (s - side) / 2.0;
    let height = side * 3f64.sqrt() / 2.0;
    let top = margin + side - height;
    let corners = [(margin, top), (margin + side, top), (s / 2.0, top + height)];
    let inside = |x: f64, y: f64| corners.iter().all(|(cx, cy)| (x - cx).hypot(y - cy) <= side);

    let mut pixels = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let mut hits = 0;
            for sy in 0..SUB {
                for sx in 0..SUB {
                    let x = px as f64 + (sx as f64 + 0.5) / SUB as f64;
                    let y = py as f64 + (sy as f64 + 0.5) / SUB as f64;
                    hits += inside(x, y) as u32;
                }
            }
            let alpha = hits as f64 / (SUB * SUB) as f64;
            let channel = |c: u8| (c as f64 * alpha).round() as u8;
            pixels.extend([channel(rgb.2), channel(rgb.1), channel(rgb.0), (alpha * 255.0).round() as u8]);
        }
    }
    pixels
}

// ---------- Win32 ----------

struct App {
    hwnd: HWND,
    dir: PathBuf,
    shared: Shared,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    /// [idle, playing]
    icons: [HICON; 2],
    taskbar_created: u32,
    added: bool,
    shown_tip: String,
    shown_playing: bool,
    /// Logged segments that can affect today's total, the pause tolerance, and
    /// the (log version, day) they were read for
    logged: Vec<(NaiveDateTime, NaiveDateTime)>,
    pause: f64,
    logged_key: Option<(u64, NaiveDate)>,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Opens a file, folder, program or URL the way Explorer would. Returns the
/// ShellExecute code: above 32 means success.
pub fn shell_open(file: &str, arguments: &str, cwd: Option<&Path>) -> usize {
    let (verb, file, arguments) = (wide("open"), wide(file), wide(arguments));
    let cwd = cwd.map(|c| wide(&c.to_string_lossy()));
    let cwd_ptr = cwd.as_ref().map_or(null(), |c| c.as_ptr());
    unsafe { ShellExecuteW(null_mut(), verb.as_ptr(), file.as_ptr(), arguments.as_ptr(), cwd_ptr, SW_SHOWNORMAL) as usize }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(once(0)).collect()
}

fn status_of(shared: &Shared) -> Status {
    shared.lock().map(|s| s.clone()).unwrap_or_default()
}

unsafe fn make_icon(size: usize, rgb: (u8, u8, u8)) -> HICON {
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = size as i32;
    info.bmiHeader.biHeight = -(size as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut bits: *mut c_void = null_mut();
    let color = CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if color.is_null() || bits.is_null() {
        return LoadIconW(null_mut(), IDI_APPLICATION);
    }
    let pixels = render_icon(size, rgb);
    copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());

    // Mask rows are 16-bit aligned. With an alpha channel its content is unused.
    let mask_bits = vec![0u8; size.div_ceil(16) * 2 * size];
    let mask = CreateBitmap(size as i32, size as i32, 1, 1, mask_bits.as_ptr() as *const c_void);
    let icon_info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
    let icon = CreateIconIndirect(&icon_info);
    DeleteObject(color);
    DeleteObject(mask);
    if icon.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        icon
    }
}

unsafe fn notify(app: &App, action: u32, tip: &str, playing: bool) -> bool {
    let mut data: NOTIFYICONDATAW = zeroed();
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = app.hwnd;
    data.uID = ICON_ID;
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = app.icons[playing as usize];
    let text = wide(tip);
    let n = text.len().min(data.szTip.len() - 1);
    data.szTip[..n].copy_from_slice(&text[..n]);
    Shell_NotifyIconW(action, &data) != 0
}

/// Updates the icon only when its state or tooltip changed. `readd` puts it
/// back after Explorer restarted.
fn refresh(readd: bool) {
    APP.with(|cell| {
        let mut guard = cell.borrow_mut();
        let Some(app) = guard.as_mut() else { return };
        if readd {
            app.added = false;
        }
        let status = status_of(&app.shared);
        let today = Local::now().date_naive();
        let key = (status.log_version, today);
        if app.logged_key != Some(key) {
            // Yesterday's segments are kept because one of them may run, or
            // merge, across midnight
            let earliest = today.pred_opt().unwrap_or(today);
            app.logged = store::read_segments(&app.dir.join(store::LOG_FILE));
            app.logged.retain(|(_, end)| end.date() >= earliest);
            app.pause = store::load_config(&app.dir).pause_seconds;
            app.logged_key = Some(key);
        }
        let now = store::now();
        let playing = status.playing(now);
        // The segment in progress may join the last logged one, so the total
        // is computed over both rather than added up
        let mut segments = app.logged.clone();
        if let Some((start, end)) = status.current {
            segments.push((store::to_local(start), store::to_local(end)));
        }
        let tip = tooltip(summarize(&segments, app.pause, today).today, state_label(&status, now));

        if app.added && tip == app.shown_tip && playing == app.shown_playing {
            return;
        }
        let action = if app.added { NIM_MODIFY } else { NIM_ADD };
        if unsafe { notify(app, action, &tip, playing) } {
            app.added = true;
            app.shown_tip = tip;
            app.shown_playing = playing;
        }
    });
}

fn show_menu() {
    // Timer messages keep arriving while the menu is open, so copy what is
    // needed instead of holding the APP borrow.
    let Some((hwnd, dir, status)) = APP.with(|cell| {
        cell.borrow().as_ref().map(|app| (app.hwnd, app.dir.clone(), status_of(&app.shared)))
    }) else {
        return;
    };

    let opened = store::now();
    let segments = store::segments_with(&dir, status.current);
    let cfg = store::load_config(&dir);
    let pause = cfg.pause_seconds;
    let summary = summarize(&segments, pause, Local::now().date_naive());
    let lines = menu_lines(&summary, state_label(&status, store::now()));

    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let add = |flags: u32, id: usize, text: &str| {
            AppendMenuW(menu, flags, id, wide(text).as_ptr());
        };
        for line in &lines {
            match line {
                // Not greyed out, to stay readable; id 0 makes a click just close the menu
                Some(text) => add(MF_STRING, 0, text),
                None => add(MF_SEPARATOR, 0, ""),
            }
        }
        add(MF_SEPARATOR, 0, "");
        add(MF_STRING, ID_DETAILS, tr!("Detailed statistics…", "详细统计…", "詳細な統計…"));
        let setup = if status.configured {
            tr!("Detect the input again…", "重新检测输入…", "入力を再検出…")
        } else {
            tr!("Run setup…", "运行设置向导…", "設定を開始…")
        };
        add(MF_STRING, ID_SETUP, setup);
        // Destroyed together with the menu it is attached to
        let languages = CreatePopupMenu();
        for (i, (value, name)) in LANGUAGES.iter().enumerate() {
            let name = if i == 0 { tr!("Same as Windows", "跟随 Windows", "Windows に合わせる") } else { name };
            let checked = if cfg.language == *value { MF_CHECKED } else { 0 };
            AppendMenuW(languages, MF_STRING | checked, ID_LANGUAGE + i, wide(name).as_ptr());
        }
        let recording = CreatePopupMenu();
        let add_recording = |flags: u32, id: usize, text: &str| {
            AppendMenuW(recording, MF_STRING | flags, id, wide(text).as_ptr());
        };
        if let Some(e) = &status.record_error {
            add_recording(MF_GRAYED, 0, e);
        }
        if let Some(e) = backup::error() {
            add_recording(MF_GRAYED, 0, &tr!(format!("Upload failed: {e}"), format!("上传失败：{e}"), format!("アップロード失敗: {e}")));
        }
        let checked = if cfg.record { MF_CHECKED } else { 0 };
        add_recording(checked, ID_RECORD, tr!("Record while playing", "弹奏时录音", "演奏中に録音"));
        let marking = if status.take.is_some() { 0 } else { MF_GRAYED };
        add_recording(marking, ID_MARK, tr!("Mark what I just played", "标记刚才弹的", "今の演奏に印を付ける"));
        add_recording(0, ID_CAMERA, tr!("Record video…", "录像…", "録画…"));
        add_recording(0, ID_RECORDINGS, tr!("Open recordings", "打开录音目录", "録音フォルダーを開く"));
        add(MF_POPUP, recording as usize, tr!("Recording", "录制", "録音・録画"));
        add(MF_POPUP, languages as usize, tr!("Language", "语言", "言語"));
        add(MF_STRING, ID_SHARE, tr!("Share statistics…", "公开统计…", "統計を公開…"));
        add(MF_STRING, ID_FOLDER, tr!("Open data folder", "打开数据目录", "データフォルダーを開く"));
        add(MF_SEPARATOR, 0, "");
        add(MF_STRING, ID_EXIT, tr!("Quit", "退出", "終了"));

        let mut point = POINT { x: 0, y: 0 };
        GetCursorPos(&mut point);
        // Without this the menu does not close when clicking elsewhere
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            point.x,
            point.y,
            0,
            hwnd,
            null(),
        );
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);

        let open = |path: &Path, arguments: &str| {
            shell_open(&path.to_string_lossy(), arguments, Some(&dir));
        };
        match chosen as usize {
            ID_DETAILS => open(&dir.join(store::GUI_EXE), ""),
            ID_CAMERA => open(&dir.join(store::GUI_EXE), "camera"),
            // The command-line tool keeps its console open when started this way
            ID_SETUP => open(&dir.join(store::CLI_EXE), "setup"),
            // Signed in: the site has the links; otherwise sign in from a console
            ID_SHARE if cfg.share_token.is_some() => crate::share::open(&format!("{}/me", crate::share::server())),
            ID_SHARE => open(&dir.join(store::CLI_EXE), "share"),
            ID_FOLDER => open(&dir, ""),
            ID_RECORD => {
                // The recorder looks at the config every few seconds
                let mut cfg = store::load_config(&dir);
                cfg.record = !cfg.record;
                let _ = store::save_config(&dir, &cfg);
            }
            ID_MARK => {
                if let Some(Err(e)) = status.take.as_ref().map(|t| take::mark(t, opened)) {
                    let text = format!("could not write the mark: {e}");
                    crate::recorder::append_log(&dir, &text);
                }
            }
            ID_RECORDINGS => {
                let folder = take::folder(&cfg);
                let _ = std::fs::create_dir_all(&folder);
                open(&folder, "");
            }
            id if (ID_LANGUAGE..ID_LANGUAGE + LANGUAGES.len()).contains(&id) => {
                // Read again: the setup wizard may have run while the menu was open
                let mut cfg = store::load_config(&dir);
                cfg.language = LANGUAGES[id - ID_LANGUAGE].0.into();
                let _ = store::save_config(&dir, &cfg);
                lang::init(&cfg.language);
                refresh(false);
            }
            ID_EXIT => {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
    }
}

/// Makes the recorder thread save the segment in progress and finish.
fn shutdown() {
    let worker = APP.with(|cell| {
        let mut guard = cell.borrow_mut();
        let app = guard.as_mut()?;
        app.stop.store(true, Ordering::Relaxed);
        app.worker.take()
    });
    if let Some(worker) = worker {
        let _ = worker.join();
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let taskbar_created = APP.with(|cell| cell.borrow().as_ref().map_or(0, |app| app.taskbar_created));
    match msg {
        WM_TRAY => {
            if matches!(lparam as u32, WM_LBUTTONUP | WM_RBUTTONUP) {
                show_menu();
            }
            0
        }
        WM_TIMER => {
            refresh(false);
            0
        }
        // Logging off or shutting down: the process is about to be killed, so save now
        WM_ENDSESSION => {
            if wparam != 0 {
                shutdown();
            }
            0
        }
        WM_CLOSE => {
            shutdown();
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            APP.with(|cell| {
                if let Some(app) = cell.borrow().as_ref() {
                    notify(app, NIM_DELETE, "", false);
                }
            });
            PostQuitMessage(0);
            0
        }
        _ if taskbar_created != 0 && msg == taskbar_created => {
            refresh(true);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Shows the tray icon and handles messages until the user quits or a close
/// request arrives. Makes `worker` save and finish before returning.
pub fn run(dir: &Path, shared: Shared, stop: Arc<AtomicBool>, worker: JoinHandle<()>) {
    unsafe {
        // Otherwise the system reports sizes for 100% scaling and the icon is blurry
        SetProcessDPIAware();
        let instance = GetModuleHandleW(null());
        let class = wide(WINDOW_CLASS);
        let mut window_class: WNDCLASSW = zeroed();
        window_class.lpfnWndProc = Some(wndproc);
        window_class.hInstance = instance;
        window_class.lpszClassName = class.as_ptr();
        RegisterClassW(&window_class);

        // Not a message-only window: those get neither TaskbarCreated nor shutdown notices
        let hwnd = CreateWindowExW(
            0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null(),
        );
        if hwnd.is_null() {
            // No window means no tray icon, but recording carries on
            let _ = worker.join();
            return;
        }

        let size = GetSystemMetrics(SM_CXSMICON).max(16) as usize;
        let app = App {
            hwnd,
            dir: dir.to_path_buf(),
            shared,
            stop,
            worker: Some(worker),
            icons: [make_icon(size, IDLE_RGB), make_icon(size, PLAYING_RGB)],
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            added: false,
            shown_tip: String::new(),
            shown_playing: false,
            logged: Vec::new(),
            pause: 0.0,
            logged_key: None,
        };
        APP.with(|cell| *cell.borrow_mut() = Some(app));
        refresh(false);
        SetTimer(hwnd, TIMER_ID, REFRESH_MS, None);

        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    shutdown();
}

/// Asks the running daemon to save and exit. Returns false if it has no window.
pub fn request_quit() -> bool {
    unsafe {
        let hwnd = FindWindowW(wide(WINDOW_CLASS).as_ptr(), null());
        !hwnd.is_null() && PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, hour: u32, minute: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, day).unwrap().and_hms_opt(hour, minute, 0).unwrap()
    }

    #[test]
    fn summary_and_menu_lines() {
        crate::lang::force_chinese();
        let segments = [
            (at(1, 20, 0), at(1, 20, 30)),
            (at(5, 21, 0), at(5, 21, 10)),
            (at(6, 20, 0), at(6, 20, 15)),
            (at(6, 21, 0), at(6, 21, 5)),
        ];
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        let summary = summarize(&segments, 120.0, today);
        assert_eq!(summary.today, 1200.0);
        assert_eq!(summary.total, 3600.0);
        assert_eq!(summary.day_count, 3);
        assert_eq!(summary.recent[0], (today, 1200.0));

        let lines = menu_lines(&summary, "弹奏中");
        assert_eq!(lines[0].as_deref(), Some("今天（弹奏中）\t0:20:00"));
        assert_eq!(lines[1].as_deref(), Some("最近 7 天\t1:00:00"));
        assert_eq!(lines[2].as_deref(), Some("累计（3 天）\t1:00:00"));
        assert_eq!(lines[3], None);
        assert_eq!(lines[4].as_deref(), Some("12-06 周日\t0:20:00"));
        assert_eq!(lines[5].as_deref(), Some("12-05 周六\t0:10:00"));
        assert_eq!(lines.len(), 7);
    }

    #[test]
    fn pauses_within_tolerance_count_as_practice() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 6).unwrap();
        // 5 minutes, a 1 minute pause, 5 minutes, then a 10 minute break and 5 more
        let segments = [
            (at(6, 20, 0), at(6, 20, 5)),
            (at(6, 20, 6), at(6, 20, 11)),
            (at(6, 20, 21), at(6, 20, 26)),
        ];
        assert_eq!(summarize(&segments, 120.0, today).today, 960.0);
        assert_eq!(summarize(&segments, 0.0, today).today, 900.0);
        // A merged segment across midnight is split between the two days
        let late = [(at(5, 23, 58), at(5, 23, 59)), (at(6, 0, 0), at(6, 0, 3))];
        let summary = summarize(&late, 120.0, today);
        assert_eq!(summary.today, 180.0);
        assert_eq!(summary.total, 300.0);
    }

    #[test]
    fn week_excludes_older_days() {
        let segments = [(at(1, 20, 0), at(1, 20, 30)), (at(10, 20, 0), at(10, 20, 10))];
        let summary = summarize(&segments, 120.0, NaiveDate::from_ymd_opt(2026, 12, 10).unwrap());
        assert_eq!(summary.week, 600.0);
        assert_eq!(summary.total, 2400.0);
    }

    #[test]
    fn empty_history_has_no_day_rows() {
        crate::lang::force_chinese();
        let summary = summarize(&[], 120.0, NaiveDate::from_ymd_opt(2026, 12, 6).unwrap());
        assert_eq!(menu_lines(&summary, "待机").len(), 3);
    }

    #[test]
    fn tooltip_shows_hours_and_minutes() {
        crate::lang::force_chinese();
        assert_eq!(tooltip(3725.0, "待机"), "吉他练习 · 今天 1:02 · 待机");
        assert!(tooltip(0.0, "未找到声卡").encode_utf16().count() < 128);
    }

    #[test]
    fn state_labels() {
        crate::lang::force_chinese();
        let mut status = Status::default();
        assert_eq!(state_label(&status, 100.0), "未设置");
        status.configured = true;
        assert_eq!(state_label(&status, 100.0), "未找到声卡");
        status.device_ok = true;
        assert_eq!(state_label(&status, 100.0), "待机");
        status.open = true;
        status.current = Some((50.0, 95.0));
        assert_eq!(state_label(&status, 100.0), "弹奏中");
    }

    #[test]
    fn icon_is_a_pick_pointing_down() {
        let size = 32;
        let px = render_icon(size, (0xF5, 0x9E, 0x0B));
        assert_eq!(px.len(), size * size * 4);
        let alpha = |x: usize, y: usize| px[(y * size + x) * 4 + 3];
        // Solid centre, transparent corners
        assert_eq!(alpha(16, 14), 255);
        for (x, y) in [(0, 0), (31, 0), (0, 31), (31, 31)] {
            assert_eq!(alpha(x, y), 0);
        }
        // Wide at the top, narrow at the bottom
        let width = |y: usize| (0..size).filter(|&x| alpha(x, y) > 127).count();
        assert!(width(6) > width(26) + 8);
        // Solid pixels are premultiplied BGRA
        let i = (14 * size + 16) * 4;
        assert_eq!(&px[i..i + 4], &[0x0B, 0x9E, 0xF5, 255]);
    }
}
