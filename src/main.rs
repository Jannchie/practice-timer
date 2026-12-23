//! Command-line tool: statistics, the setup wizard, installing and updating.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::thread::sleep;
use std::time::{Duration, Instant};

use chrono::Local;
use practice_timer::audio::{self, Msg};
use practice_timer::detect::{self, ChannelStats, Detector};
use practice_timer::store::{self, fmt, CLI_EXE, DAEMON_EXE, GUI_EXE};
use practice_timer::{backup, lang, share, take, tr, tray};
use windows_sys::Win32::System::Console::GetConsoleProcessList;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const RELEASES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/releases");
const PACKAGE: &str = "practice-timer-windows-x64.zip";
const APP_DIR: &str = "GuitarPracticeTimer";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "GuitarPracticeTimer";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn usage() -> &'static str {
    tr!(
        "\
Guitar practice timer

  practice-timer            show statistics
  practice-timer setup      find the input your instrument is plugged into
  practice-timer monitor    show the live level and whether it counts as playing
  practice-timer devices    list input devices
  practice-timer install    install for this user and start at login
  practice-timer update     install the latest release
  practice-timer share      upload daily totals for badges and a calendar (`share off` stops)
  practice-timer record     record the instrument while you play: `record on [folder]`, `record off`, `record upload <remote>`
  practice-timer uninstall  stop and remove the autostart entry (keeps your records)",
        "\
吉他练习计时

  practice-timer            查看统计
  practice-timer setup      自动找出乐器接在哪个输入上
  practice-timer monitor    实时显示电平，以及是否算作在弹奏
  practice-timer devices    列出录音设备
  practice-timer install    安装到当前用户，登录后自动在后台计时
  practice-timer update     更新到最新版本
  practice-timer share      上传每天的时长，生成徽章和日历（share off 关闭）
  practice-timer record     弹奏时录下乐器的声音：record on [目录]、record off、record upload <远端>
  practice-timer uninstall  停止并取消自启动（保留练习记录）",
        "\
ギター練習タイマー

  practice-timer            統計を表示
  practice-timer setup      楽器がつながっている入力を検出
  practice-timer monitor    レベルと、演奏と判定されているかをリアルタイム表示
  practice-timer devices    入力デバイスの一覧
  practice-timer install    現在のユーザーにインストールし、ログイン時に起動
  practice-timer update     最新版に更新
  practice-timer share      日ごとの時間をアップロードしてバッジとカレンダーを作成（share off で停止）
  practice-timer record     演奏中の音を録音：record on [フォルダー]、record off、record upload <リモート>
  practice-timer uninstall  停止して自動起動を解除（練習記録は残ります）"
    )
}

fn main() {
    let dir = store::data_dir();
    lang::init(&store::load_config(&dir).language);
    let args: Vec<String> = env::args().skip(1).collect();
    let command = args.first().map_or("stats", String::as_str);
    let assume_yes = args.iter().any(|a| a == "--yes");

    let result = match command {
        "stats" => cmd_stats(&dir),
        "setup" => cmd_setup(&dir, assume_yes),
        "monitor" => cmd_monitor(&dir),
        "devices" => cmd_devices(),
        "install" => cmd_install(&dir, assume_yes),
        "update" => cmd_update(&dir),
        "share" if args.get(1).is_some_and(|a| a == "off") => cmd_share_off(&dir),
        "share" => cmd_share(&dir),
        "sync" => share::sync(&dir),
        "record" => cmd_record(&dir, &args[1..]),
        "uninstall" => cmd_uninstall(),
        _ => {
            println!("practice-timer {VERSION}\n{}", usage());
            Ok(())
        }
    };
    if let Err(e) = &result {
        eprintln!("{}", tr!(format!("Error: {e}"), format!("出错：{e}"), format!("エラー: {e}")));
    }
    // Started by double-click or from the tray menu: the console would vanish
    // before anything could be read
    if owns_console() {
        print!("\n{}", tr!("Press Enter to close…", "按回车键关闭…", "Enter キーで閉じます…"));
        let _ = io::stdout().flush();
        let _ = io::stdin().lock().read_line(&mut String::new());
    }
    if result.is_err() {
        std::process::exit(1);
    }
}

/// True when this process is the only one attached to its console, i.e. the
/// console was created for it rather than inherited from a shell.
fn owns_console() -> bool {
    let mut ids = [0u32; 2];
    unsafe { GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 }
}

fn daemon_running(dir: &Path) -> bool {
    store::acquire_lock(dir).is_none()
}

fn cmd_stats(dir: &Path) -> Result<()> {
    let running = daemon_running(dir);
    // The segment the daemon is recording right now is not in the log yet
    let open = if running { store::read_open(&dir.join(store::OPEN_FILE)) } else { None };
    let segments = store::segments_with(dir, open);

    let cfg = store::load_config(dir);
    let days = store::daily_totals(&store::merge_pauses(&segments, cfg.pause_seconds));
    let today = Local::now().date_naive();
    if days.is_empty() {
        println!("{}", tr!("No practice recorded yet.", "还没有练习记录。", "練習記録はまだありません。"));
    } else {
        println!("{}", tr!("Date            Time  Sessions", "日期            时长  次数", "日付            時間  回数"));
        let skip = days.len().saturating_sub(14);
        for (day, (seconds, count)) in days.iter().skip(skip) {
            println!("{day}  {:>8}  {count:>4}", fmt(*seconds));
        }
        let week: f64 = days.iter().filter(|(d, _)| (today - **d).num_days() < 7).map(|(_, v)| v.0).sum();
        let total: f64 = days.values().map(|v| v.0).sum();
        let today_total = fmt(days.get(&today).map_or(0.0, |v| v.0));
        let (week, total, count) = (fmt(week), fmt(total), days.len());
        let unit = if count == 1 { "day" } else { "days" };
        println!();
        println!("{}", tr!(
            format!("Today        {today_total}"),
            format!("今天      {today_total}"),
            format!("今日      {today_total}")
        ));
        println!("{}", tr!(
            format!("Last 7 days  {week}"),
            format!("最近 7 天 {week}"),
            format!("直近 7 日 {week}")
        ));
        println!(
            "{}",
            tr!(
                format!("Total        {total} ({count} {unit})"),
                format!("累计      {total}（{count} 天）"),
                format!("累計      {total}（{count} 日）")
            )
        );
    }

    println!();
    let state = match (running, open, &cfg.device) {
        (_, _, None) => {
            tr!(
                "not set up, run `practice-timer setup`",
                "未设置，请运行 practice-timer setup",
                "未設定です。practice-timer setup を実行してください"
            ).to_string()
        }
        (true, Some((start, end)), _) => {
            let length = fmt(end - start);
            tr!(
                format!("running, current segment {length}"),
                format!("运行中，当前这一段已有 {length}"),
                format!("動作中、現在の区間は {length}")
            )
        }
        (true, None, _) => tr!("running", "运行中", "動作中").to_string(),
        (false, _, _) => tr!("not running", "未运行", "停止中").to_string(),
    };
    println!("{}", tr!(
        format!("Background timer: {state}"),
        format!("后台计时：{state}"),
        format!("バックグラウンド計測: {state}")
    ));
    if let Some(device) = &cfg.device {
        let input = cfg.channel;
        println!("{}", tr!(
            format!("Input: {device}, input {input}"),
            format!("输入：{device} 第 {input} 路"),
            format!("入力: {device} 入力 {input}")
        ));
    }
    println!("{}", tr!(
        format!("Data folder: {}", dir.display()),
        format!("数据目录：{}", dir.display()),
        format!("データフォルダー: {}", dir.display())
    ));
    Ok(())
}

/// Turns audio recording on or off or sets where recordings are uploaded to, and
/// shows what is set. The daemon notices the change by itself.
fn cmd_record(dir: &Path, args: &[String]) -> Result<()> {
    let mut cfg = store::load_config(dir);
    match args.first().map(String::as_str) {
        None => {}
        Some("on") => {
            cfg.record = true;
            if let Some(folder) = args.get(1) {
                fs::create_dir_all(folder)?;
                // The daemon has another working directory
                cfg.recording_dir = Some(std::path::absolute(folder)?.to_string_lossy().into());
            }
        }
        Some("off") => cfg.record = false,
        Some("upload") if args.len() == 2 => {
            cfg.recording_remote = match args[1].as_str() {
                "off" => None,
                remote => {
                    backup::check(remote)?;
                    Some(remote.to_string())
                }
            };
        }
        Some(_) => return Err("record on [folder] | off | upload <remote:bucket/folder> | upload off".into()),
    }
    if !args.is_empty() {
        store::save_config(dir, &cfg)?;
    }
    let folder = take::folder(&cfg);
    if cfg.record {
        println!("{}", tr!(
            format!("Recording is on: {}", folder.display()),
            format!("录音已开启：{}", folder.display()),
            format!("録音はオンです: {}", folder.display())
        ));
        // The folder itself may not exist before the first recording
        if let Some(free) = folder.ancestors().find(|p| p.exists()).and_then(take::free_bytes) {
            let free = free >> 30;
            println!("{}", tr!(
                format!("Free space: {free} GB"),
                format!("剩余空间：{free} GB"),
                format!("空き容量: {free} GB")
            ));
        }
    } else {
        println!("{}", tr!("Recording is off.", "录音已关闭。", "録音はオフです。"));
    }
    if let Some(remote) = &cfg.recording_remote {
        println!("{}", tr!(
            format!("Uploading to: {remote}"),
            format!("上传到：{remote}"),
            format!("アップロード先: {remote}")
        ));
    }
    Ok(())
}

/// Collects levels per (device index, channel index) for `duration`, ignoring
/// the first `skip` blocks of each device while it settles.
fn collect(rx: &Receiver<Msg>, duration: Duration, skip: usize) -> HashMap<(usize, usize), Vec<f64>> {
    let deadline = Instant::now() + duration;
    let mut levels: HashMap<(usize, usize), Vec<f64>> = HashMap::new();
    let mut seen: HashMap<usize, usize> = HashMap::new();
    while let Some(left) = deadline.checked_duration_since(Instant::now()) {
        let Ok(msg) = rx.recv_timeout(left) else { break };
        let Msg::Levels { source, db, .. } = msg else { continue };
        let count = seen.entry(source).or_insert(0);
        *count += 1;
        if *count <= skip {
            continue;
        }
        for (index, level) in db.into_iter().enumerate() {
            levels.entry((source, index)).or_default().push(level);
        }
    }
    levels
}

/// Listens to every input of every device while the user first stays quiet and
/// then plays; the input that reacts is the instrument.
fn cmd_setup(dir: &Path, assume_yes: bool) -> Result<()> {
    let mut cfg = store::load_config(dir);
    let devices = audio::input_devices()?;
    let (tx, rx) = channel();
    let streams: Vec<_> = devices
        .iter()
        .enumerate()
        .filter_map(|(i, (name, _))| audio::open_stream(name, i, None, tx.clone()).ok())
        .collect();
    if streams.is_empty() {
        return Err(tr!("no input device could be opened", "没有可以打开的录音设备", "開ける入力デバイスがありません").into());
    }

    println!(
        "{}",
        tr!(
            "Step 1 of 2: don't play. Measuring background noise for 3 seconds…",
            "第 1 步（共 2 步）：先不要弹。正在测量底噪，3 秒…",
            "ステップ 1/2: 弾かずにお待ちください。ノイズを 3 秒間測定しています…"
        )
    );
    let quiet = collect(&rx, Duration::from_millis(3500), 5);
    println!(
        "{}",
        tr!(
            "Step 2 of 2: now play! Strum or pick for 6 seconds…",
            "第 2 步（共 2 步）：现在开始弹，随便弹 6 秒…",
            "ステップ 2/2: 弾いてください。6 秒間測定します…"
        )
    );
    let play = collect(&rx, Duration::from_secs(6), 0);
    drop(streams);

    let stats: Vec<ChannelStats> = play
        .iter()
        .filter_map(|(&(source, index), levels)| {
            let quiet = quiet.get(&(source, index))?;
            ChannelStats::measure(&devices[source].0, index + 1, quiet, levels, cfg.margin_db)
        })
        .collect();
    let found = detect::candidates(stats);
    let chosen = match found.len() {
        0 => {
            return Err(tr!(
                "no input reacted to your playing. Check the cable, the volume knob on the \
                 guitar and the input gain on the interface, then run setup again",
                "没有哪一路输入对弹奏有反应。请检查连接线、吉他上的音量旋钮和声卡的输入增益，然后重新运行 setup",
                "演奏に反応した入力がありません。ケーブル、ギターの音量ノブ、オーディオインターフェースの入力ゲインを確認し、もう一度 setup を実行してください"
            )
            .into())
        }
        1 => &found[0],
        _ => choose(&found, assume_yes),
    };

    let (device, input) = (&chosen.device, chosen.channel);
    let (noise, signal) = (chosen.quiet_db, chosen.signal_db);
    println!();
    println!(
        "{}",
        tr!(
            format!("Found it: {device}, input {input} (noise {noise:.0} dB, playing {signal:.0} dB)"),
            format!("找到了：{device} 第 {input} 路（底噪 {noise:.0} dB，弹奏 {signal:.0} dB）"),
            format!("検出しました: {device} 入力 {input}（ノイズ {noise:.0} dB、演奏 {signal:.0} dB）")
        )
    );
    if signal < detect::DEFAULT_CEILING_DB {
        println!(
            "{}",
            tr!(
                "The signal is weak. Turning up the input gain on the interface makes detection more reliable.",
                "信号偏弱。把声卡上的输入增益调高一些，检测会更可靠。",
                "信号が弱めです。オーディオインターフェースの入力ゲインを上げると、検出が安定します。"
            )
        );
    }

    cfg.device = Some(device.clone());
    cfg.channel = input;
    cfg.noise_floor_db = Some(noise);
    cfg.signal_db = Some(signal);
    store::save_config(dir, &cfg)?;

    if daemon_running(dir) {
        stop_daemon(dir);
        start_daemon(dir)?;
        println!("{}", tr!(
            "The background timer now uses this input.",
            "后台计时已切换到这一路输入。",
            "バックグラウンド計測をこの入力に切り替えました。"
        ));
    }
    Ok(())
}

/// Several inputs reacted, for example a loopback device mirroring the
/// interface. Lists them strongest first and lets the user pick.
fn choose(found: &[ChannelStats], assume_yes: bool) -> &ChannelStats {
    println!();
    println!("{}", tr!("Several inputs reacted:", "有多路输入对弹奏有反应：", "複数の入力が反応しました:"));
    for (i, s) in found.iter().enumerate() {
        let (n, device, input, gain) = (i + 1, &s.device, s.channel, s.gain());
        println!(
            "{}",
            tr!(
                format!("  {n}. {device}, input {input} (+{gain:.0} dB while playing)"),
                format!("  {n}. {device} 第 {input} 路（弹奏时 +{gain:.0} dB）"),
                format!("  {n}. {device} 入力 {input}（演奏時 +{gain:.0} dB）")
            )
        );
    }
    if assume_yes {
        return &found[0];
    }
    print!("{}", tr!("Which one? [1]: ", "选哪一个？[1]：", "どれを使いますか？ [1]: "));
    let _ = io::stdout().flush();
    let mut answer = String::new();
    let _ = io::stdin().lock().read_line(&mut answer);
    let picked = answer.trim().parse::<usize>().ok().filter(|n| (1..=found.len()).contains(n)).unwrap_or(1);
    &found[picked - 1]
}

fn cmd_monitor(dir: &Path) -> Result<()> {
    let cfg = store::load_config(dir);
    let Some(device) = &cfg.device else {
        return Err(tr!(
            "not set up yet, run `practice-timer setup` first",
            "还没有设置，请先运行 practice-timer setup",
            "まだ設定されていません。先に practice-timer setup を実行してください"
        )
        .into());
    };
    let input = cfg.channel;
    let index = input.max(1) - 1;
    let (tx, rx) = channel();
    let _stream = audio::open_stream(device, 0, None, tx)?;
    println!(
        "{}",
        tr!(
            format!("{device}, input {input}. Ctrl+C to stop."),
            format!("{device} 第 {input} 路。按 Ctrl+C 结束。"),
            format!("{device} 入力 {input}。Ctrl+C で終了します。")
        )
    );

    let mut detector = Detector::new(cfg.margin_db, cfg.noise_floor_db, cfg.signal_db);
    let mut last_draw = Instant::now();
    let (mut peak, mut sound) = (f64::MIN, false);
    loop {
        match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Msg::Levels { db, .. }) => {
                let Some(&level) = db.get(index) else {
                    let count = db.len();
                    return Err(tr!(
                        format!("the device has only {count} input(s)"),
                        format!("设备只有 {count} 路输入"),
                        format!("デバイスの入力は {count} 個しかありません")
                    )
                    .into());
                };
                peak = peak.max(level);
                sound |= detector.feed(level);
            }
            Ok(Msg::Error { text, .. }) => return Err(text.into()),
            Err(_) => return Err(tr!(
                "no audio data for 3 seconds",
                "超过 3 秒没有收到音频数据",
                "3 秒以上、音声データを受信していません"
            ).into()),
        }
        if last_draw.elapsed() >= Duration::from_millis(500) {
            let state = if sound {
                tr!("● sound", "● 有声音", "● 音あり")
            } else {
                tr!("○ quiet", "○ 安静  ", "○ 無音  ")
            };
            let threshold = detector.threshold();
            let line = tr!(
                format!("{state}  level {peak:>5.0} dB  threshold {threshold:>5.0} dB"),
                format!("{state}  电平 {peak:>5.0} dB  阈值 {threshold:>5.0} dB"),
                format!("{state}  レベル {peak:>5.0} dB  しきい値 {threshold:>5.0} dB")
            );
            print!("\r{line}    ");
            io::stdout().flush()?;
            last_draw = Instant::now();
            (peak, sound) = (f64::MIN, false);
        }
    }
}

fn cmd_devices() -> Result<()> {
    for (name, channels) in audio::input_devices()? {
        println!("{}", tr!(
            format!("{name} ({channels} inputs)"),
            format!("{name}（{channels} 路）"),
            format!("{name}（{channels} 入力）")
        ));
    }
    Ok(())
}

fn install_dir() -> Result<PathBuf> {
    Ok(PathBuf::from(env::var("LOCALAPPDATA")?).join(APP_DIR))
}

fn cmd_install(src: &Path, assume_yes: bool) -> Result<()> {
    let dst = install_dir()?;
    fs::create_dir_all(&dst)?;
    // An update runs this from a folder without a config
    lang::init(&store::load_config(&dst).language);
    if fs::canonicalize(src)? != fs::canonicalize(&dst)? {
        // The tool last: its version decides whether an update is still needed
        for name in [GUI_EXE, DAEMON_EXE, CLI_EXE] {
            replace_exe(&src.join(name), &dst.join(name))
                .map_err(|e| tr!(
                    format!("could not copy {name}: {e}"),
                    format!("复制 {name} 失败：{e}"),
                    format!("{name} をコピーできませんでした: {e}")
                ))?;
        }
    }
    // Left behind by early versions
    let _ = fs::remove_file(dst.join("practice-stats.cmd"));

    let daemon = dst.join(DAEMON_EXE);
    let value = format!("\"{}\"", daemon.display());
    let registered = Command::new("reg")
        .args(["add", RUN_KEY, "/v", RUN_VALUE, "/t", "REG_SZ", "/d", &value, "/f"])
        .stdout(Stdio::null())
        .status()?
        .success();
    if !registered {
        return Err(tr!("could not write the autostart entry", "写入自启动项失败", "自動起動を登録できませんでした").into());
    }
    println!("{}", tr!(
        format!("Installed to {}", dst.display()),
        format!("已安装到 {}", dst.display()),
        format!("{} にインストールしました", dst.display())
    ));

    if store::load_config(&dst).device.is_none() {
        println!();
        if let Err(e) = cmd_setup(&dst, assume_yes) {
            println!("{}", tr!(
                format!("Setup did not finish: {e}."),
                format!("设置没有完成：{e}。"),
                format!("設定が完了しませんでした: {e}。")
            ));
            println!(
                "{}",
                tr!(
                    "Nothing is recorded until it does. Run `practice-timer setup`, or use the tray menu.",
                    "完成之前不会记录练习。请运行 practice-timer setup，或者从托盘菜单里打开设置向导。",
                    "完了するまで練習は記録されません。practice-timer setup を実行するか、トレイメニューから設定を開いてください。"
                )
            );
        }
        println!();
    }

    stop_daemon(&dst);
    start_daemon(&dst)?;
    println!(
        "{}",
        tr!(
            "The background timer is running and will start whenever you log in.",
            "后台计时已启动，以后登录 Windows 时会自动运行。",
            "バックグラウンド計測を開始しました。次回からはログイン時に自動で起動します。"
        )
    );
    println!(
        "{}",
        tr!(
            "Click the guitar pick in the system tray to see your statistics.",
            "点击系统托盘里的拨片图标可以查看统计。",
            "システムトレイのピックのアイコンをクリックすると、統計を表示できます。"
        )
    );
    Ok(())
}

/// Copies `src` over `dst`, which may be running: Windows does not let a
/// running executable be overwritten, but it can be renamed.
fn replace_exe(src: &Path, dst: &Path) -> io::Result<()> {
    let old = dst.with_extension("old");
    if dst.exists() {
        fs::rename(dst, &old)?;
    }
    if let Err(e) = fs::copy(src, dst) {
        let _ = fs::remove_file(dst);
        let _ = fs::rename(&old, dst);
        return Err(e);
    }
    // Fails while the old one is still running; the next install overwrites it
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Runs a program that ships with Windows and returns its output.
fn system_tool(name: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(store::system_program(name)).args(args).stdin(Stdio::null()).output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The version in the address that `releases/latest` redirects to.
fn version_in(url: &str) -> Option<&str> {
    let version = url.trim().rsplit_once("/tag/v")?.1;
    parse_version(version).map(|_| version)
}

fn parse_version(version: &str) -> Option<[u32; 3]> {
    let parts = version.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u32>>>()?;
    parts.try_into().ok()
}

/// Downloads the latest release if it is newer and lets its own `install`
/// replace this one. Also run by the daemon once a day.
fn cmd_update(dir: &Path) -> Result<()> {
    if fs::canonicalize(dir)? != fs::canonicalize(install_dir()?)? {
        return Err(tr!(
            "only the installed copy can be updated, run `practice-timer install` first",
            "只能更新已安装的版本，请先运行 practice-timer install",
            "更新できるのはインストール済みのものだけです。先に practice-timer install を実行してください"
        )
        .into());
    }
    let latest = format!("{RELEASES}/latest");
    let url = system_tool("curl.exe", &["-fsSLI", "-m", "30", "-o", "NUL", "-w", "%{url_effective}", &latest])?;
    let version = version_in(&url).ok_or_else(|| {
        tr!(format!("no release found at {url}"), format!("没有找到发布版本：{url}"), format!("リリースが見つかりません: {url}"))
    })?;
    if parse_version(version) <= parse_version(VERSION) {
        println!("{}", tr!(
            format!("{VERSION} is the latest version."),
            format!("已是最新版本 {VERSION}。"),
            format!("{VERSION} は最新版です。")
        ));
        return Ok(());
    }

    println!("{}", tr!(
        format!("Updating {VERSION} to {version}…"),
        format!("正在从 {VERSION} 更新到 {version}…"),
        format!("{VERSION} から {version} に更新しています…")
    ));
    let staging = dir.join("update");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging)?;
    let result = install_release(version, &staging);
    let _ = fs::remove_dir_all(&staging);
    result
}

fn install_release(version: &str, staging: &Path) -> Result<()> {
    let zip = staging.join(PACKAGE);
    let (zip, folder) = (zip.to_string_lossy(), staging.to_string_lossy());
    let url = format!("{RELEASES}/download/v{version}/{PACKAGE}");
    system_tool("curl.exe", &["-fsSL", "-m", "600", "-o", &zip, &url])?;
    system_tool("tar.exe", &["-xf", &zip, "-C", &folder])?;
    if !Command::new(staging.join(CLI_EXE)).arg("install").status()?.success() {
        return Err(tr!(
            "the new version could not be installed",
            "新版本安装失败",
            "新しいバージョンをインストールできませんでした"
        ).into());
    }
    Ok(())
}

fn cmd_share(dir: &Path) -> Result<()> {
    if store::load_config(dir).share_token.is_none() {
        println!(
            "{}",
            tr!(
                "Only the time practised per day is uploaded, and anyone can see it on the site.",
                "只上传每天的练习时长，网站上任何人都能看到。",
                "アップロードするのは日ごとの練習時間だけで、サイト上で誰でも閲覧できます。"
            )
        );
        share::link(dir)?;
    }
    share::sync(dir)?;
    let page = format!("{}/me", share::server());
    println!(
        "{}",
        tr!(
            format!("Shared. The calendar and badges for a README are at {page}"),
            format!("已公开。可放进 README 的日历和徽章在 {page}"),
            format!("公開しました。README 用のカレンダーとバッジ: {page}")
        )
    );
    share::open(&page);
    Ok(())
}

fn cmd_share_off(dir: &Path) -> Result<()> {
    share::unlink(dir)?;
    println!(
        "{}",
        tr!(
            "Sharing is off, and this computer's data was deleted from the site.",
            "已关闭公开统计，这台电脑的数据已从网站删除。",
            "公開統計をオフにし、このコンピューターのデータをサイトから削除しました。"
        )
    );
    Ok(())
}

fn cmd_uninstall() -> Result<()> {
    let dst = install_dir()?;
    let _ = Command::new("reg")
        .args(["delete", RUN_KEY, "/v", RUN_VALUE, "/f"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    stop_daemon(&dst);
    println!(
        "{}",
        tr!(
            "Stopped the background timer and removed the autostart entry.",
            "已停止后台计时并取消自启动。",
            "バックグラウンド計測を停止し、自動起動を解除しました。"
        )
    );
    println!(
        "{}",
        tr!(
            format!("Your practice records are kept in {}", dst.display()),
            format!("练习记录保留在 {}", dst.display()),
            format!("練習記録は {} に残っています", dst.display())
        )
    );
    Ok(())
}

/// Asks the daemon to save and exit; kills it if it has not done so within
/// 3 seconds. In that case the checkpoint file restores the segment in
/// progress on the next start.
fn stop_daemon(dir: &Path) {
    let wait_for_exit = || {
        let deadline = Instant::now() + Duration::from_secs(3);
        while daemon_running(dir) && Instant::now() < deadline {
            sleep(Duration::from_millis(100));
        }
        !daemon_running(dir)
    };
    if tray::request_quit() && wait_for_exit() {
        return;
    }
    kill(DAEMON_EXE);
    wait_for_exit();
}

fn kill(exe: &str) {
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", exe])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Starts the daemon through ShellExecute so it does not inherit this
/// process's output handles; otherwise a caller reading our output through a
/// pipe would wait until the daemon exits. Explorer does the launching: as a
/// child of this process, the daemon would be killed along with the app whose
/// terminal ran the command, for example when that app updates itself.
fn start_daemon(dir: &Path) -> Result<()> {
    let daemon = format!("\"{}\"", dir.join(DAEMON_EXE).display());
    let code = tray::shell_open("explorer.exe", &daemon, Some(dir));
    if code <= 32 {
        return Err(tr!(
            format!("could not start the background timer (code {code})"),
            format!("启动后台进程失败（代码 {code}）"),
            format!("バックグラウンド計測を起動できませんでした（コード {code}）")
        )
        .into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert_eq!(version_in("https://github.com/a/b/releases/tag/v0.10.0\n"), Some("0.10.0"));
        // Without any release GitHub redirects to the list
        assert_eq!(version_in("https://github.com/a/b/releases"), None);
        assert_eq!(version_in("https://github.com/a/b/releases/tag/v1.0-beta"), None);
        assert!(parse_version("0.10.0") > parse_version("0.9.9"));
        assert!(parse_version(VERSION).is_some());
    }

    #[test]
    fn replaces_an_existing_file() {
        let dir = env::temp_dir().join(format!("practice-timer-replace-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (new, dst) = (dir.join("new.exe"), dir.join("app.exe"));
        fs::write(&new, "new").unwrap();
        fs::write(&dst, "old").unwrap();
        replace_exe(&new, &dst).unwrap();
        assert_eq!(fs::read_to_string(&dst).unwrap(), "new");
        // A failed copy puts the previous file back
        assert!(replace_exe(&dir.join("missing.exe"), &dst).is_err());
        assert_eq!(fs::read_to_string(&dst).unwrap(), "new");
        let _ = fs::remove_dir_all(dir);
    }
}
