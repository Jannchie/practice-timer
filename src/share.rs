//! Uploading daily totals to the statistics site, which turns them into
//! badges and a calendar that can be embedded in a README.

use std::env;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use chrono::Local;
use serde_json::{json, Value};

use crate::store::{self, Config};
use crate::{tr, tray};
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The client id the site expects in the device authorization flow.
const CLIENT_ID: &str = "practice-timer";
const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// The statistics site. `PRACTICE_TIMER_SERVER` points at another one, for testing.
pub fn server() -> String {
    env::var("PRACTICE_TIMER_SERVER").unwrap_or_else(|_| "https://practice.jannchie.com".into())
}

/// Posts JSON with the curl that ships with Windows. The body goes through
/// stdin, so tokens in it do not show up in the process list.
fn post(path: &str, body: &Value, bearer: Option<&str>) -> Result<(u16, Value)> {
    let mut command = Command::new(store::system_program("curl.exe"));
    command.args(["-sS", "-m", "30", "-X", "POST", "-H", "Content-Type: application/json"]);
    if let Some(token) = bearer {
        command.args(["-H", &format!("Authorization: Bearer {token}")]);
    }
    let url = format!("{}{path}", server());
    command.args(["--data-binary", "@-", "-w", "\n%{http_code}", &url]);
    // The daemon has no console, and curl would otherwise open one
    command.creation_flags(CREATE_NO_WINDOW);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    child.stdin.take().ok_or("no stdin")?.write_all(body.to_string().as_bytes())?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let (body, status) = text.rsplit_once('\n').ok_or("no response")?;
    Ok((status.trim().parse()?, serde_json::from_str(body).unwrap_or(Value::Null)))
}

/// The body of a 200 response, or the response as an error.
fn ok((status, body): (u16, Value)) -> Result<Value> {
    if status == 200 { Ok(body) } else { Err(format!("{status} {body}").into()) }
}

/// Opens a page of the site in the default browser. `PRACTICE_TIMER_NO_BROWSER`
/// turns this off, for tests that drive a browser of their own.
pub fn open(url: &str) {
    if env::var_os("PRACTICE_TIMER_NO_BROWSER").is_none() {
        tray::shell_open(url, "", None);
    }
}

/// Seconds per local day, with pauses merged as the statistics show them.
pub fn payload(segments: &[store::Span], pause: f64, utc_offset_minutes: i32) -> Value {
    let days: Vec<_> = store::daily_totals(&store::merge_pauses(segments, pause))
        .into_iter()
        .map(|(day, (seconds, _))| json!([day.to_string(), seconds.round()]))
        .collect();
    json!({ "utcOffset": utc_offset_minutes, "days": days })
}

/// What `upload` sends for the log and settings as they are now.
pub fn current(dir: &Path, cfg: &Config) -> Value {
    let offset = Local::now().offset().local_minus_utc() / 60;
    payload(&store::segments_with(dir, None), cfg.pause_seconds, offset)
}

pub fn sync(dir: &Path) -> Result<()> {
    upload(dir, &current(dir, &store::load_config(dir)))
}

/// Sends the whole history. A rejected token means the computer was removed
/// on the site, so sharing is turned off here as well.
pub fn upload(dir: &Path, body: &Value) -> Result<()> {
    let mut cfg = store::load_config(dir);
    let Some(token) = cfg.share_token.clone() else {
        return Err(tr!("sharing is off", "没有开启公开统计", "公開統計はオフです").into());
    };
    let mut body = body.clone();
    body["token"] = json!(token);
    match post("/api/upload", &body, None)? {
        (401, _) => {
            cfg.share_token = None;
            store::save_config(dir, &cfg)?;
            Err(tr!(
                "this computer was removed on the site, sharing is now off",
                "这台电脑已在网站上被移除，公开统计已关闭",
                "このコンピューターはサイトで削除されたため、公開統計をオフにしました"
            )
            .into())
        }
        response => ok(response).map(drop),
    }
}

/// Signs this computer in through the browser and stores its upload token.
pub fn link(dir: &Path) -> Result<()> {
    let code = ok(post("/api/auth/device/code", &json!({ "client_id": CLIENT_ID }), None)?)?;
    let field = |name: &str| code[name].as_str().map(str::to_string).ok_or(format!("no {name} in {code}"));
    let (device_code, user_code, page) =
        (field("device_code")?, field("user_code")?, field("verification_uri_complete")?);
    let mut interval = code["interval"].as_u64().unwrap_or(5).max(1);
    let expires = Instant::now() + Duration::from_secs(code["expires_in"].as_u64().unwrap_or(600));

    println!(
        "{}",
        tr!(
            format!("Sign in and allow this computer in the browser. The code is {user_code}.\n{page}"),
            format!("请在浏览器中登录并允许这台电脑。验证码是 {user_code}。\n{page}"),
            format!("ブラウザーでサインインし、このコンピューターを許可してください。コードは {user_code} です。\n{page}")
        )
    );
    open(&page);

    let request = json!({ "grant_type": DEVICE_GRANT, "device_code": device_code, "client_id": CLIENT_ID });
    let session = loop {
        if Instant::now() > expires {
            return Err(tr!("the code expired", "验证码已过期", "コードの有効期限が切れました").into());
        }
        sleep(Duration::from_secs(interval));
        let (status, body) = post("/api/auth/device/token", &request, None)?;
        if status == 200 {
            break body["access_token"].as_str().ok_or("no access_token")?.to_string();
        }
        match body["error"].as_str() {
            Some("authorization_pending") => {}
            Some("slow_down") => interval += 5,
            Some("access_denied") => return Err(tr!("denied in the browser", "已在浏览器中拒绝", "ブラウザーで拒否されました").into()),
            _ => return Err(format!("{status} {body}").into()),
        }
    };

    let name = env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows".into());
    let device = ok(post("/api/devices", &json!({ "name": name }), Some(&session))?)?;
    let mut cfg = store::load_config(dir);
    cfg.share_token = Some(device["token"].as_str().ok_or("no token")?.to_string());
    store::save_config(dir, &cfg)?;
    Ok(())
}

/// Removes this computer and its data from the site and forgets the token.
pub fn unlink(dir: &Path) -> Result<()> {
    let mut cfg = store::load_config(dir);
    let Some(token) = cfg.share_token.take() else { return Ok(()) };
    let result = post("/api/devices/remove", &json!({ "token": token }), None);
    store::save_config(dir, &cfg)?;
    match result? {
        (401, _) => Ok(()),
        response => ok(response).map(drop),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn payload_has_one_entry_per_day_with_pauses_merged() {
        let at = |d, h, m| NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap();
        // Two segments a minute apart count as one, the pause included
        let segments = [(at(5, 20, 0), at(5, 20, 10)), (at(5, 20, 11), at(5, 20, 20)), (at(6, 9, 0), at(6, 9, 5))];
        let body = payload(&segments, 120.0, 540);
        assert_eq!(body, json!({ "utcOffset": 540, "days": [["2026-12-05", 1200.0], ["2026-12-06", 300.0]] }));
    }
}
