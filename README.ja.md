# practice-timer

[English](README.md) | [简体中文](README.zh-CN.md)

practice-timer は、ギターの練習時間を記録する Windows 用トレイアプリです。オーディオインターフェースの入力を監視するため、タイマーの開始や停止の操作は不要です。

![統計ウィンドウ：練習カレンダー、直近 30 日、時間帯別の累計](docs/screenshot.ja.png)

<sub>画像はサンプルデータです。</sub>

ハムノイズ、ピックアップの切り替え、ギターの挿しっぱなしは練習時間に含まれません。測定するのは音量レベルだけで、録音をオンにしない限り音声は保存しません。統計の公開やアップロードを設定しない限り、通信は GitHub での更新確認のみです。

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
| `practice-timer record on [フォルダー]` | 演奏中に録音（後述）。`record off` で停止 |
| `practice-timer record upload <リモート>` | 完了した録音・録画を rclone でアップロード（後述）。`record upload off` で停止 |
| `practice-timer uninstall` | 停止して自動起動を解除（練習記録は残ります） |

## 録音

トレイメニューの「録音・録画 → 演奏中に録音」を選択すると、演奏の区間ごとにモノラル 24 bit の FLAC ファイルが `Music\Practice` に保存されます。ファイル名には日時とその時点での累計練習時間が入ります（例: `2026-12-23_16-18-45_226h.flac`）。内容はインターフェースの入力信号そのもので、最初の音の 3 秒前から始まります。PC 上のアンプシミュレーターの音は含まれないため、エフェクトは後から選択できます。ファイルを DAW のトラックに置き、アンプシミュレーターをプラグインとして追加してください。

48 kHz で 1 時間あたり約 300 MB です。ディスクの空き容量が 2 GB を下回ると録音を停止します。「今の演奏に印を付ける」は、ファイル名と位置を同じフォルダーの `marks.csv` に記録します。アップロードを設定しない限り、録音はこの PC にのみ保存されます。

### 録画

「録音・録画 → 録画…」で、カメラのプレビューと録画ボタンのあるウィンドウが開きます。カメラはこのウィンドウが開いている間だけ動作します。動画は同じフォルダーに保存され、1 時間あたり約 3 GB です。自動では削除されません。

[ffmpeg](https://ffmpeg.org/) がインストールされている場合、動画は 1080p の MOV となり、2 つの音声トラックを含みます。エフェクトなしの楽器の音（ロスレス 24 bit）と、マイクの音です。ヘッドホンでの演奏時も、どちらも映像と同期します。編集ソフトで 1 つ目のトラックにアンプシミュレーターを追加し、2 つ目をミュートしてください。楽器の音は `…_video.flac` としても保存されます。ffmpeg がない場合、MP4 と FLAC は別々のファイルのままです。

### クラウドストレージへのアップロード

録音と録画は、完了後すぐに Backblaze B2 や S3 などへアップロードできます。`rclone config` で [rclone](https://rclone.org/) を設定し、リモートとフォルダーを指定してください。

```powershell
practice-timer record upload b2:my-bucket/practice
```

リモートのファイルは追加のみで、削除されません。`recording_days` を設定した場合、ローカルの古いファイルはすべてのアップロードが完了してから削除されます。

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
| `recording_dir` | `null` | 録音フォルダー。`null` は `Music\Practice` |
| `recording_days` | `0` | 録音の保存日数。印を付けたもの、名前を変えたもの、移動したものは削除されません。`0` はすべて保存 |
| `recording_remote` | `null` | rclone による録音・録画のアップロード先 |

練習記録は `practice_log.csv` に 1 区間 1 行で保存されます。

## 制限事項

- 選択した入力の音はすべて記録されます。ギターに限りません。
- DAW やアンプシミュレーターが ASIO でインターフェースを使用する場合、ドライバーが共有モードでの録音にも対応している必要があります。多くのドライバーは対応しています。

## ライセンス

[MIT](LICENSE)
