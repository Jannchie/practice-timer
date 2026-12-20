# practice-timer

[English](README.md) | [日本語](README.ja.md)

practice-timer 是一个 Windows 托盘程序，通过监听声卡输入记录吉他练习时长，不需要手动开始或停止计时。

![统计窗口：练习日历、最近 30 天和各时段累计](docs/screenshot.zh-CN.png)

<sub>图中为示例数据。</sub>

底噪、切换拾音器、琴一直插着都不会计入时长。程序只测量电平，不保存音频；除了到 GitHub 检查更新，不访问网络。

## 安装

需要 64 位 Windows 10 或 11。新建一个空文件夹，在其中打开 PowerShell 执行：

```powershell
curl.exe -LO https://github.com/Jannchie/practice-timer/releases/latest/download/practice-timer-windows-x64.zip
tar.exe -xf practice-timer-windows-x64.zip
.\practice-timer.exe install
```

安装时按提示先安静 3 秒，再弹 6 秒，程序会选中有反应的那一路输入。不需要管理员权限。从源码构建则执行 `cargo build --release`，再运行 `target\release\practice-timer.exe install`。

## 使用

系统托盘中会出现一个拨片图标，待机时灰色，弹奏时橙色。点击可查看时长，选择“详细统计…”打开上图的窗口（需要 WebView2，Windows 11 已自带）。

2 分钟以内的停顿算作练习，更长的不算。不足 5 秒的声音不记录。

命令行工具位于 `%LOCALAPPDATA%\GuitarPracticeTimer`：

| 命令 | 作用 |
|---|---|
| `practice-timer` | 查看统计 |
| `practice-timer setup` | 重新检测输入，例如更换声卡之后 |
| `practice-timer monitor` | 实时显示电平，以及是否判定为弹奏 |
| `practice-timer update` | 立即更新到最新版本 |
| `practice-timer uninstall` | 停止并移除自启动项，保留练习记录 |

## 设置

编辑同一目录下的 `practice_config.json`，然后退出托盘程序，重新运行 `practice-timerd.exe`。

| 键 | 默认值 | 含义 |
|---|---|---|
| `pause_seconds` | `120` | 算作练习的最长停顿，对历史记录同样生效 |
| `margin_db` | `12` | 高于底噪多少分贝视为有声音 |
| `language` | `"auto"` | `"en"`、`"zh"`、`"ja"`，或跟随 Windows 语言 |
| `auto_update` | `true` | 每天检查新版本，在没有弹奏时安装 |

练习记录保存在 `practice_log.csv`，每行一段。

## 限制

- 所选输入上的任何声音都会计入，不限于吉他。
- DAW 或音箱模拟软件通过 ASIO 使用声卡时，驱动需要同时允许共享模式录音。多数驱动支持。

## 许可证

[MIT](LICENSE)
