# practice-timer

[简体中文](README.zh-CN.md)

practice-timer records how long you play guitar by listening to the input of your audio interface. It runs in the system tray and starts with Windows, so there is no timer to start or stop.

- **Playing is told apart from noise.** The threshold follows the noise floor, and a steady level such as pickup hum is not counted. Switching pickups or leaving the guitar plugged in does not add practice time.
- **The input is found automatically.** A setup wizard listens to every input of every device while you play and selects the one that reacts.
- **Only levels are measured.** Audio is never stored and nothing leaves the machine.
- **The background process is small**: about 2 MB of private memory and 0.3% of one CPU core.

Windows 10 and 11 only for now.

## Install

Requires the [Rust toolchain](https://rustup.rs). In the repository directory:

```
cargo build --release
target\release\practice-timer.exe install
```

`install` copies the three executables to `%LOCALAPPDATA%\GuitarPracticeTimer`, adds an autostart entry for the current user and runs the setup wizard. Administrator rights are not required.

## Quick start

The wizard has two steps: stay quiet for 3 seconds, then play for 6 seconds. It then reports the input it selected.

A guitar pick now sits in the system tray; Windows may place it in the overflow area. It is grey when idle and orange while you play. Hover for today's total, click for statistics and settings. "Detailed statistics" in the menu opens a window with a practice calendar, the last 30 days, totals by time of day and daily records. The window is drawn with WebView2, which ships with Windows 11.

The same statistics are available from a terminal:

```
> %LOCALAPPDATA%\GuitarPracticeTimer\practice-timer.exe
Date            Time  Sessions
2026-12-06   1:12:15     2
2026-12-07   0:11:02     3

Today        0:11:02
Last 7 days  1:23:17
Total        1:23:17 (2 days)

Background timer: running
Input: Analog In 1/2 (Studio 2+), input 2
```

## What counts as practice

- A level at least 12 dB above the tracked noise floor is sound.
- Pauses of up to 2 minutes count as practice. This covers reading the tab, watching a lesson or working out a fingering.
- A longer pause is not counted. Time stops at the last sound before it and resumes at the first sound after it.
- Bursts of sound shorter than 5 seconds are dropped. This covers bumping a string or plugging in the cable.
- Only the input your instrument is on is measured, and only above 30 Hz. Switching on a microphone on another input makes many interfaces drift for several seconds, and that drift leaks across inputs; it sits below any instrument's range.

The pause tolerance is applied when totals are computed, not when recording. Changing `pause_seconds` re-evaluates your whole history.

## Commands

| Command | Purpose |
|---|---|
| `practice-timer` | Show statistics |
| `practice-timer setup` | Run the wizard again, after changing interface or input |
| `practice-timer monitor` | Show the live level, the current threshold and whether it counts as playing |
| `practice-timer devices` | List input devices |
| `practice-timer install` | Install for the current user and start at login |
| `practice-timer uninstall` | Stop and remove the autostart entry; records are kept |

## Configuration

Settings are stored in `practice_config.json` in the data folder and take effect when the background process restarts.

| Key | Default | Meaning |
|---|---|---|
| `margin_db` | `12` | How far above the noise floor counts as sound |
| `pause_seconds` | `120` | Longest pause that still counts as practice |
| `gap_seconds` | `20` | Silence that ends a segment in the raw log |
| `min_seconds` | `5` | Shortest segment that is recorded |
| `language` | `"auto"` | `"en"`, `"zh"`, or follow the system language |

`device` and `channel` are written by the wizard.

Records are appended to `practice_log.csv`, one raw segment per line in local time. Pauses are not included here; statistics add them back according to `pause_seconds`.

```
start,end,seconds
2026-12-06T20:50:41,2026-12-06T20:53:24,163.9
2026-12-06T20:54:05,2026-12-06T20:55:40,94.8
```

## Limitations

- Windows only. The audio code is portable; the tray icon, autostart and single-instance lock are not.
- If an amp simulator or DAW uses the interface through ASIO, the driver must still allow shared-mode capture at the same time. Most do; with one that does not, the tray shows that the device cannot be found.
- Any instrument-level signal on the selected input is counted. The detection is not specific to guitar.

## License

[MIT](LICENSE)
