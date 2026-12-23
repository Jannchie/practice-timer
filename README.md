# practice-timer

[简体中文](README.zh-CN.md) | [日本語](README.ja.md)

practice-timer is a Windows tray app that logs how long you play guitar. It listens to your audio interface, so there is no timer to start or stop.

![Statistics window with a practice calendar, the last 30 days and totals by time of day](docs/screenshot.png)

<sub>Sample data.</sub>

Hum, pickup switching and a guitar left plugged in are not counted. Audio is measured and, unless you turn on recording, not saved. Unless you turn on sharing or uploads, the only network traffic is the update check on GitHub.

## Install

Windows 10 or 11, 64-bit. In PowerShell, in an empty folder:

```powershell
curl.exe -LO https://github.com/Jannchie/practice-timer/releases/latest/download/practice-timer-windows-x64.zip
tar.exe -xf practice-timer-windows-x64.zip
.\practice-timer.exe install
```

The installer asks you to stay quiet for 3 seconds, then play for 6, and picks the input that reacted. Administrator rights are not needed. To build from source, run `cargo build --release` and then `target\release\practice-timer.exe install`.

## Use

A guitar pick appears in the system tray, grey when idle and orange while you play. Click it for your totals, or choose "Detailed statistics…" for the window above, which needs WebView2 (included in Windows 11). The same menu switches the language: English, Chinese or Japanese.

Pauses of up to 2 minutes count as practice. Longer ones do not, and neither do sounds shorter than 5 seconds.

The command-line tool is in `%LOCALAPPDATA%\GuitarPracticeTimer`:

| Command | |
|---|---|
| `practice-timer` | Show statistics |
| `practice-timer setup` | Detect the input again, for example after changing interfaces |
| `practice-timer monitor` | Show the live level and whether it counts as playing |
| `practice-timer update` | Install the latest release now |
| `practice-timer share` | Share daily totals, see below; `share off` stops and deletes them |
| `practice-timer record on [folder]` | Record the instrument while you play, see below; `record off` stops |
| `practice-timer record upload <remote>` | Upload finished recordings through rclone, see below; `record upload off` stops |
| `practice-timer uninstall` | Stop and remove the autostart entry; records are kept |

## Recording

With "Recording → Record while playing" in the tray menu, every stretch of playing is saved as a mono 24-bit FLAC file in `Music\Practice`. File names hold the time and the total hours practiced so far, such as `2026-12-23_16-18-45_226h.flac`. The file holds the input as the interface delivers it, starting 3 seconds before the first note. Audio from an amp simulator on the computer is not in it, so the effects can be chosen later: put the file on a DAW track and add the amp simulator as a plugin.

An hour takes roughly 300 MB at 48 kHz. Recording stops when less than 2 GB is left on the disk. "Mark what I just played" notes the file and position in `marks.csv` in the same folder. Recordings stay on this computer unless an upload is set up.

### Video

"Recording → Record video…" opens a window with the camera picture and a record button. The camera is on only while this window is open. Videos are saved in the same folder, about 3 GB per hour, and are never deleted automatically.

With [ffmpeg](https://ffmpeg.org/) installed, the result is a 1080p MOV file with two sound tracks: the instrument as lossless 24-bit audio without effects, and the microphone. Both are in sync with the picture, also when playing over headphones. In a video editor, add the amp simulator to the first track and mute the second. The instrument is also saved as `…_video.flac`. Without ffmpeg, the MP4 and FLAC files stay separate.

### Upload to cloud storage

Recordings and videos can be uploaded to Backblaze B2, S3 and other services as soon as they are finished. Set up [rclone](https://rclone.org/) with `rclone config`, then name the remote and folder:

```powershell
practice-timer record upload b2:my-bucket/practice
```

Files are only added to the remote, never deleted there. With `recording_days` set, local files are deleted only after everything has been uploaded.

## Sharing

"Share statistics…" in the tray menu signs this computer in to [practice.jannchie.com](https://practice.jannchie.com) with a passkey or GitHub. From then on it uploads the time practised per day, nothing else, and the site turns it into a calendar and badges for a README:

```markdown
![practice calendar](https://practice.jannchie.com/u/<name>/calendar.svg)
![practice this week](https://shields.jannchie.com/endpoint?url=https%3A%2F%2Fpractice.jannchie.com%2Fu%2F<name>%2Fshield.json%3Fmetric%3Dweek)
```

Several computers can share to one account. Removing a computer, or the account, on the site deletes its data. The server is in [`server/`](server).

## Settings

Edit `practice_config.json` in the same folder, then quit the tray app and start `practice-timerd.exe` again.

| Key | Default | |
|---|---|---|
| `pause_seconds` | `120` | Longest pause that counts as practice; also applies to past records |
| `margin_db` | `12` | How far above the background noise counts as sound |
| `auto_update` | `true` | Check for a new release daily and install it while you are not playing |
| `recording_dir` | `null` | Folder for recordings; `null` is `Music\Practice` |
| `recording_days` | `0` | Delete recordings after this many days, except marked, renamed or moved ones; `0` keeps all |
| `recording_remote` | `null` | Where rclone uploads recordings to |

Records are in `practice_log.csv`, one line per stretch of playing.

## Limitations

- Anything on the selected input is counted, not only guitar.
- If a DAW or amp simulator uses the interface through ASIO, the driver must also allow shared-mode recording. Most do.

## License

[MIT](LICENSE)
