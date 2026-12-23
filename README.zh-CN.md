# practice-timer

[English](README.md) | [日本語](README.ja.md)

practice-timer 是一个 Windows 托盘程序，通过监听声卡输入记录吉他练习时长，不需要手动开始或停止计时。

![统计窗口：练习日历、最近 30 天和各时段累计](docs/screenshot.zh-CN.png)

<sub>图中为示例数据。</sub>

底噪、切换拾音器、琴一直插着都不会计入时长。程序只测量电平，除非开启录音，否则不保存音频。除非开启公开统计或上传，否则只会访问 GitHub 检查更新。

## 安装

需要 64 位 Windows 10 或 11。新建一个空文件夹，在其中打开 PowerShell 执行：

```powershell
curl.exe -LO https://github.com/Jannchie/practice-timer/releases/latest/download/practice-timer-windows-x64.zip
tar.exe -xf practice-timer-windows-x64.zip
.\practice-timer.exe install
```

安装时按提示先安静 3 秒，再弹 6 秒，程序会选中有反应的那一路输入。不需要管理员权限。从源码构建则执行 `cargo build --release`，再运行 `target\release\practice-timer.exe install`。

## 使用

系统托盘中会出现一个拨片图标，待机时灰色，弹奏时橙色。点击可查看时长，选择“详细统计…”打开上图的窗口（需要 WebView2，Windows 11 已自带）。界面语言也在这个菜单里切换，支持中文、英文和日文。

2 分钟以内的停顿算作练习，更长的不算。不足 5 秒的声音不记录。

命令行工具位于 `%LOCALAPPDATA%\GuitarPracticeTimer`：

| 命令 | 作用 |
|---|---|
| `practice-timer` | 查看统计 |
| `practice-timer setup` | 重新检测输入，例如更换声卡之后 |
| `practice-timer monitor` | 实时显示电平，以及是否判定为弹奏 |
| `practice-timer update` | 立即更新到最新版本 |
| `practice-timer share` | 公开每天的时长，见下文；`share off` 关闭并删除已上传的数据 |
| `practice-timer record on [目录]` | 弹奏时录音，见下文；`record off` 关闭 |
| `practice-timer record upload <远端>` | 通过 rclone 上传录制完成的文件，见下文；`record upload off` 关闭 |
| `practice-timer uninstall` | 停止并移除自启动项，保留练习记录 |

## 录音

在托盘菜单中选择「录制 → 弹奏时录音」后，每段弹奏保存为一个单声道 24 bit FLAC 文件，位于 `音乐\Practice`（`Music\Practice`）。文件名包含录制时间与截至当时的累计练习小时数，例如 `2026-12-23_16-18-45_226h.flac`。文件内容为声卡输入的原始信号，从第一个音之前 3 秒开始，不含电脑上音箱模拟软件的声音，因此效果可以后期选择：将文件放入 DAW 音轨，再加载音箱模拟插件。

48 kHz 下每小时约 300 MB。磁盘剩余空间不足 2 GB 时停止录音。「标记刚才弹的」将文件名与位置记录到同一目录的 `marks.csv`。未配置上传时，录音只保存在本机。

### 录像

「录制 → 录像…」打开带有摄像头预览与录制按钮的窗口，摄像头仅在该窗口打开期间启用。录像保存在同一目录，每小时约 3 GB，不会自动删除。

安装 [ffmpeg](https://ffmpeg.org/) 后，录像保存为 1080p MOV 文件，包含两条音轨：无损 24 bit 的乐器干声，以及麦克风声音。两者均与画面同步，戴耳机弹奏时同样有效。在剪辑软件中为第一条音轨加载音箱模拟插件，并将第二条静音即可。干声另存为 `…_video.flac`。未安装 ffmpeg 时，MP4 与 FLAC 文件分开保存。

### 上传到云端存储

录音与录像可以在录制完成后立即上传到 Backblaze B2、S3 等服务。先用 `rclone config` 配置 [rclone](https://rclone.org/)，再指定远端与目录：

```powershell
practice-timer record upload b2:my-bucket/practice
```

远端文件只增不删。设置 `recording_days` 后，全部文件上传完成才会删除本地旧文件。

## 公开统计

托盘菜单中的“公开统计…”会让这台电脑用 passkey 或 GitHub 登录 [practice.jannchie.com](https://practice.jannchie.com)。之后程序只上传每天的练习时长，网站据此生成可以放进 README 的日历和徽章：

```markdown
![practice calendar](https://practice.jannchie.com/u/<用户名>/calendar.svg)
![practice this week](https://shields.jannchie.com/endpoint?url=https%3A%2F%2Fpractice.jannchie.com%2Fu%2F<用户名>%2Fshield.json%3Fmetric%3Dweek)
```

多台电脑可以上传到同一个账号。在网站上移除电脑或删除账号时，对应的数据会一并删除。服务端代码在 [`server/`](server)。

## 设置

编辑同一目录下的 `practice_config.json`，然后退出托盘程序，重新运行 `practice-timerd.exe`。

| 键 | 默认值 | 含义 |
|---|---|---|
| `pause_seconds` | `120` | 算作练习的最长停顿，对历史记录同样生效 |
| `margin_db` | `12` | 高于底噪多少分贝视为有声音 |
| `auto_update` | `true` | 每天检查新版本，在没有弹奏时安装 |
| `recording_dir` | `null` | 录音目录；`null` 表示 `Music\Practice` |
| `recording_days` | `0` | 录音保留天数，已标记、改名或移走的文件不会删除；`0` 表示全部保留 |
| `recording_remote` | `null` | rclone 上传录音录像的目标位置 |

练习记录保存在 `practice_log.csv`，每行一段。

## 限制

- 所选输入上的任何声音都会计入，不限于吉他。
- DAW 或音箱模拟软件通过 ASIO 使用声卡时，驱动需要同时允许共享模式录音。多数驱动支持。

## 许可证

[MIT](LICENSE)
