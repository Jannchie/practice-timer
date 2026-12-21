# practice-timer

[English](README.md) | [简体中文](README.zh-CN.md)

practice-timer は、ギターの練習時間を記録する Windows 用トレイアプリです。オーディオインターフェースの入力を監視するため、タイマーの開始や停止の操作は不要です。

![統計ウィンドウ：練習カレンダー、直近 30 日、時間帯別の累計](docs/screenshot.ja.png)

<sub>画像はサンプルデータです。</sub>

ハムノイズ、ピックアップの切り替え、ギターの挿しっぱなしは練習時間に含まれません。測定するのは音量レベルだけで、音声は保存しません。統計を公開しない限り、通信は GitHub での更新確認のみです。

## インストール

64 ビット版の Windows 10 または 11 が必要です。空のフォルダーで PowerShell を開き、次を実行します。

```powershell
curl.exe -LO https://github.com/Jannchie/practice-timer/releases/latest/download/practice-timer-windows-x64.zip
tar.exe -xf practice-timer-windows-x64.zip
.\practice-timer.exe install
```

案内に従って 3 秒間静かにし、続けて 6 秒間弾くと、反応した入力が選択されます。管理者権限は不要です。ソースからビルドする場合は `cargo build --release` の後に `target\release\practice-timer.exe install` を実行します。

## 使い方

システムトレイにピックのアイコンが表示されます。待機中は灰色、演奏中はオレンジ色です。クリックすると練習時間を確認でき、「詳細な統計…」で上の画像のウィンドウが開きます（WebView2 が必要。Windows 11 には付属）。表示言語も同じメニューで切り替えられます（日本語、英語、中国語）。

2 分以内の中断は練習時間に含まれ、それより長い中断は含まれません。5 秒未満の音は記録されません。

コマンドラインツールは `%LOCALAPPDATA%\GuitarPracticeTimer` にあります。

| コマンド | 内容 |
|---|---|
| `practice-timer` | 統計を表示 |
| `practice-timer setup` | 入力を再検出（インターフェースの変更後など） |
| `practice-timer monitor` | レベルと演奏判定をリアルタイム表示 |
| `practice-timer update` | 最新版に今すぐ更新 |
| `practice-timer share` | 日ごとの時間を公開（後述）。`share off` で停止し、アップロード済みのデータを削除 |
| `practice-timer uninstall` | 停止して自動起動を解除（練習記録は残ります） |

## 統計の公開

トレイメニューの「統計を公開…」を選ぶと、このコンピューターが passkey または GitHub で [practice.jannchie.com](https://practice.jannchie.com) にサインインします。以降は日ごとの練習時間だけをアップロードし、サイトが README に貼れるカレンダーとバッジを生成します。

```markdown
![practice calendar](https://practice.jannchie.com/u/<ユーザー名>/calendar.svg)
![practice this week](https://shields.jannchie.com/endpoint?url=https%3A%2F%2Fpractice.jannchie.com%2Fu%2F<ユーザー名>%2Fshield.json%3Fmetric%3Dweek)
```

複数のコンピューターから同じアカウントにアップロードできます。サイトでコンピューターやアカウントを削除すると、そのデータも削除されます。サーバーのコードは [`server/`](server) にあります。

## 設定

同じフォルダーの `practice_config.json` を編集し、トレイアプリを終了してから `practice-timerd.exe` を起動し直します。

| キー | 既定値 | 内容 |
|---|---|---|
| `pause_seconds` | `120` | 練習に含める中断の上限（秒）。過去の記録にも適用 |
| `margin_db` | `12` | ノイズより何 dB 大きければ音とみなすか |
| `auto_update` | `true` | 新しいバージョンを毎日確認し、演奏していないときにインストール |

練習記録は `practice_log.csv` に 1 区間 1 行で保存されます。

## 制限事項

- 選択した入力の音はすべて記録されます。ギターに限りません。
- DAW やアンプシミュレーターが ASIO でインターフェースを使用する場合、ドライバーが共有モードでの録音にも対応している必要があります。多くのドライバーは対応しています。

## ライセンス

[MIT](LICENSE)
