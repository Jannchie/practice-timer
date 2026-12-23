//! The camera window: a preview and a button that records it, with the sound of
//! a microphone, next to the recordings of the instrument. The page does the
//! recording; this side writes the file.

use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

use practice_timer::mix::{self, DryRecorder, Sound};
use practice_timer::recorder::append_log;
use practice_timer::store::{self, Config};
use practice_timer::{take, tr};
use serde_json::json;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use wry::http::{Request, Response};
use wry::{PermissionKind, PermissionResponse, WebContext, WebViewBuilder};

pub const WINDOW_CLASS: &str = "GuitarPracticeTimerCamera";

pub fn title() -> &'static str {
    tr!("Record video", "录像", "録画")
}

/// `device` is the input of the instrument.
fn page(device: Option<&str>) -> String {
    let text = json!({
        "device": device,
        "locale": tr!("en", "zh-CN", "ja"),
        "camera": tr!("Camera", "摄像头", "カメラ"),
        "mic": tr!("Microphone", "麦克风", "マイク"),
        "noMic": tr!("None", "无", "なし"),
        "start": tr!("Start recording", "开始录像", "録画を開始"),
        "stop": tr!("Stop", "停止", "停止"),
        "recording": tr!("Recording", "录像中", "録画中"),
        "merging": tr!("Adding the dry signal…", "正在合成干声…", "ドライ音を合成中…"),
        "saved": tr!("Saved: ", "已保存：", "保存しました: "),
        "lost": tr!("The camera was disconnected", "摄像头已断开", "カメラが切断されました"),
    });
    include_str!("camera.html").replace("__DATA__", &text.to_string())
}

/// The recording in progress.
struct Recording {
    path: PathBuf,
    /// Kept open until everything is done: a file that is still open for
    /// writing is not uploaded
    file: File,
    began: Instant,
    /// The instrument, or why it is not recorded
    dry: Result<DryRecorder, String>,
    sound: Sound,
}

/// Writes what the page records to `folder`.
struct Videos {
    data_dir: PathBuf,
    folder: PathBuf,
    /// Name and channel (0-based) of the input the instrument is on
    input: Option<(String, usize)>,
    current: Mutex<Option<Recording>>,
}

impl Videos {
    fn new(dir: &Path, cfg: &Config) -> Self {
        Self {
            data_dir: dir.to_path_buf(),
            folder: take::folder(cfg),
            input: cfg.device.clone().map(|device| (device, cfg.channel_index())),
            current: Mutex::new(None),
        }
    }

    /// Answers a request of the page.
    fn handle(&self, path: &str, query: Option<&str>, body: &[u8]) -> io::Result<String> {
        let mut current = self.current.lock().map_err(|_| io::Error::other("lock"))?;
        match path {
            "/start" => {
                let has = |word| query.is_some_and(|q| q.split('&').any(|w| w == word));
                let sound = Sound { mic: has("mic"), guide: has("guide") };
                *current = Some(self.start(if has("webm") { "webm" } else { "mp4" }, sound)?);
                Ok(String::new())
            }
            // The recorder of the page runs now
            "/began" => {
                current.as_mut().ok_or(io::ErrorKind::NotFound)?.began = Instant::now();
                Ok(String::new())
            }
            "/chunk" => {
                take::check_space(&self.folder)?;
                current.as_mut().ok_or(io::ErrorKind::NotFound)?.file.write_all(body)?;
                Ok(String::new())
            }
            "/stop" => {
                let length: f64 = query.and_then(|q| q.parse().ok()).unwrap_or(0.0);
                current.take().map_or(Ok(String::new()), |r| r.finish(length, &self.data_dir))
            }
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn start(&self, extension: &str, sound: Sound) -> io::Result<Recording> {
        fs::create_dir_all(&self.folder)?;
        take::check_space(&self.folder)?;
        let path = self.folder.join(take::file_name(&self.data_dir, store::now(), extension));
        let file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        let dry = match &self.input {
            Some((device, channel)) => DryRecorder::start(device.clone(), *channel, &take::dry_path(&path)),
            None => Err(tr!("no input is set up", "还没有设置输入", "入力が未設定です").into()),
        };
        Ok(Recording { path, file, began: Instant::now(), dry, sound })
    }
}

impl Recording {
    /// Merges the picture with the dry signal. If that is not possible the
    /// separate files stay. Returns what to tell the user.
    fn finish(self, length: f64, data_dir: &Path) -> io::Result<String> {
        let name = |path: &Path| path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let flac = take::dry_path(&self.path);
        let size = self.file.metadata()?.len();
        let dry = self.dry.and_then(DryRecorder::finish);
        if size == 0 {
            // The page could not record; nothing of worth is lost
            fs::remove_file(&self.path)?;
            if dry.is_ok() {
                fs::remove_file(flac)?;
            }
            return Ok(String::new());
        }
        let merged = self.path.with_extension("mov");
        let result = dry.and_then(|dry| {
            let folder = self.path.parent().unwrap_or(&self.path);
            take::check_space_for(folder, size + dry.samples * 3).map_err(|e| e.to_string())?;
            mix::merge(&self.path, &flac, &dry, self.began, length, self.sound, &merged)
                .inspect_err(|_| _ = fs::remove_file(&merged))
        });
        match result {
            // Everything in it is in the new file, too
            Ok(how) => {
                fs::remove_file(&self.path)?;
                append_log(data_dir, &format!("{}: {how}", name(&merged)));
                Ok(name(&merged))
            }
            Err(e) => {
                let video = name(&self.path);
                Ok(tr!(
                    format!("{video} (without the dry signal: {e})"),
                    format!("{video}（未合成干声：{e}）"),
                    format!("{video}（ドライ音は未合成: {e}）")
                ))
            }
        }
    }
}

fn respond(status: u16, content_type: &str, body: String) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .body(Cow::Owned(body.into_bytes()))
        .unwrap_or_default()
}

pub fn run(dir: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();
    let window = super::window(title(), WINDOW_CLASS, (860.0, 620.0), (520.0, 400.0)).build(&event_loop)?;

    let videos = Arc::new(Videos::new(dir, &store::load_config(dir)));
    let exit = event_loop.create_proxy();
    let mut context = WebContext::new(Some(dir.join("webview")));
    let webview = WebViewBuilder::new_with_web_context(&mut context)
        .with_background_color(super::background(&window))
        .with_permission_handler(|kind| match kind {
            PermissionKind::Camera | PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        // Served from an address of its own: cameras are only for secure origins
        .with_asynchronous_custom_protocol("camera".into(), move |_, request: Request<Vec<u8>>, reply| match request.uri().path() {
            "/" => reply.respond(respond(200, "text/html; charset=utf-8", page(videos.input.as_ref().map(|(device, _)| device.as_str())))),
            "/exit" => {
                let _ = exit.send_event(());
                reply.respond(respond(200, "text/plain", String::new()));
            }
            // Merging takes a while and must not freeze the window. The page
            // waits for each reply, so requests stay in order
            _ => {
                let videos = videos.clone();
                thread::spawn(move || {
                    let uri = request.uri();
                    let (status, text) = match videos.handle(uri.path(), uri.query(), request.body()) {
                        Ok(text) => (200, text),
                        Err(e) => (500, e.to_string()),
                    };
                    reply.respond(respond(status, "text/plain; charset=utf-8", text));
                });
            }
        })
        .with_url("camera://localhost/")
        .build(&window)?;

    let mut closing = false;
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            // The page first saves the last second. Closing again does not wait for it
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                if closing || webview.evaluate_script("closeWindow()").is_err() {
                    *control_flow = ControlFlow::Exit;
                }
                closing = true;
            }
            Event::UserEvent(()) => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_end_up_in_one_file() {
        let dir = std::env::temp_dir().join(format!("practice-camera-{}", std::process::id()));
        let cfg = Config { recording_dir: Some(dir.to_string_lossy().into()), ..Config::default() };
        let video = Videos::new(&dir, &cfg);
        assert!(video.handle("/chunk", None, b"early").is_err());
        video.handle("/start", Some("mp4"), b"").unwrap();
        video.handle("/chunk", None, b"one").unwrap();
        video.handle("/chunk", None, b"two").unwrap();
        let saved = video.handle("/stop", Some("2.0"), b"").unwrap();
        assert!(video.handle("/chunk", None, b"late").is_err());
        // Without an interface the video stays as it is
        let (name, _) = saved.split_once(".mp4").unwrap();
        assert_eq!(fs::read(dir.join(format!("{name}.mp4"))).unwrap(), b"onetwo");
        fs::remove_file(dir.join(format!("{name}.mp4"))).unwrap();

        // Nothing came from the page: nothing is left behind
        video.handle("/start", Some("mp4"), b"").unwrap();
        video.handle("/stop", None, b"").unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        let _ = fs::remove_dir_all(dir);
    }
}
