# pt-p700-print

Brother PT-P700 ラベルプリンターへ、**プリンタードライバーを使わず**に画像を
ドットバイドット（1 画素 = 1 ドット、180 dpi）で印刷する Rust 製のライブラリ + CLI。
QR コードなどを限界解像度で崩さず出力することを目的としています。

公式「ラスターコマンドリファレンス PT-P700 v1.0」に基づき、ラスターコマンドの
生成・USB 送受信・32 バイトステータス解析を実装しています。Windows / Linux 対応。

## 仕組み

- 解像度 180 × 180 dpi、ヘッドは 128 ピン。各ラスターラインは常に 16 バイト
  (128 ビット、MSB first)。画像はテープ幅ごとの余白ピンで中央寄せ配置されます。
- 画像の **高さ方向＝テープ幅方向**（最大ドット数はテープ幅で決まる）、
  **幅方向＝テープ長手方向**（1 列 = 1 ラスターライン）。
- 2 値化は固定閾値のみ・等倍（ディザリング／拡縮なし）。
- USB は `rusb`(libusb) を使用（VID `0x04F9` / PID `0x2061`、Printer クラス）。

| テープ幅 | 印刷可能ドット数（画像高さの上限） |
|---|---|
| 3.5 mm | 24 |
| 6 mm | 32 |
| 9 mm | 50 |
| 12 mm | 70 |
| 18 mm | 112 |
| 24 mm | 128 |

長さ方向の上限は 7086 ドット（TZe テープ ≒ 1000 mm）。

## ビルド

```sh
cargo build --release
# バイナリ: target/release/pt-p700-print
```

## 使い方（CLI）

```sh
# 接続中のプリンターと装着テープを表示
pt-p700-print --list

# 画像を印刷（テープ幅はプリンターから自動検出）
pt-p700-print label.png

# テープ幅を明示し、閾値・余白などを指定
pt-p700-print label.png --tape 24 --threshold 100 --margin-mm 3

# 実機に送らず、送信予定のコマンド列をファイルへ書き出して検証（--tape 必須）
pt-p700-print label.png --tape 24 --dry-run job.bin
```

### 主なオプション

| オプション | 既定 | 説明 |
|---|---|---|
| `--tape <mm>` | 自動検出 | テープ幅 `3.5/6/9/12/18/24`。`--dry-run` 時は必須 |
| `--threshold <0-255>` | 128 | これより暗い画素を黒ドットにする |
| `--no-cut` | （カットする） | 印刷後にテープをカットしない |
| `--mirror` | off | 左右反転（裏貼り透明テープ等向け） |
| `--chain` | off | 連結印刷（最後のラベルを送り出さない） |
| `--margin-mm <mm>` | 2.0 | 端の余白（最小約 2 mm） |
| `--dry-run <FILE>` | — | USB へ送らずコマンド列をファイル出力 |
| `--list` | — | プリンター情報を表示して終了 |

## プラットフォーム別セットアップ

libusb でデバイスへ直接アクセスするため、各 OS で以下の準備が必要です。

### Linux

プリンタークラス機器は `usblp` カーネルドライバーが掴むため、本ツールは
セッション中だけ自動でデタッチします（`set_auto_detach_kernel_driver`）。
非 root で実行する場合は同梱の udev ルール
[packaging/udev/99-ptp700.rules](packaging/udev/99-ptp700.rules) を
インストールしてください（`TAG+="uaccess"` でログイン中のユーザーに ACL を付与、
`plugdev` グループは非 logind 環境向けのフォールバック）。

同梱のインストールスクリプトが楽です:

```sh
./packaging/install.sh                # udev ルールのみ
./packaging/install.sh --with-binary  # CLI も cargo install
./packaging/install.sh --uninstall    # udev ルールを削除
```

手で行う場合:

```sh
sudo cp packaging/udev/99-ptp700.rules /etc/udev/rules.d/
sudo udevadm control --reload-rules && sudo udevadm trigger
# ケーブルを抜き差しすると確実です
```

### Windows

libusb でアクセスするには、デバイスに **WinUSB** ドライバーを割り当てる必要が
あります（[Zadig](https://zadig.akeo.ie/) などを使用）。
**Brother 純正ドライバーとは排他**になり、純正ドライバーでの印刷へ戻すには
ドライバーの割り当てを元に戻してください。

## ライブラリとして使う

```rust
use pt_p700_print::{print_image, PrintOptions, UsbSink};

let img = image::open("label.png")?.to_luma8();
let mut sink = UsbSink::open()?;
let status = print_image(&img, &PrintOptions::default(), &mut sink)?;
```

`Sink` トレイトを実装すれば、USB 以外（テスト用メモリ／ファイル等）へも出力できます。
`FileSink` は `--dry-run` 用の実装です。

## テスト用画像の生成

```sh
cargo run --example gen_test_image -- testdata
```

12mm / 24mm テープ向けに以下の 3 パターンずつ生成されます（1 px = 1 dot）。

| ファイル | 用途 |
|---|---|
| `asymmetric_NNmm.png` | 上下・左右の向き確認（L 字マーク） |
| `gradient_bars_NNmm.png` | 2 値化閾値の確認（8 段階の縦縞） |
| `dot_grid_NNmm.png` | ドットバイドット精度の確認（4 px ピッチの 1 px ドット） |

12mm 用は印刷可能 70 dot に合わせて高さ 70 px、24mm 用は 128 px です。

## 注意点

- **印刷の向き**: 画像 y=0 は印刷時の「上」（高位ピン）に割り当てています。
  リファレンスのピン図は排出方向基準で解釈の余地がありましたが、実機印刷で確認済みです。
  左右反転が必要な用途（裏貼り透明テープ等）には `--mirror` を使用してください。
- USB + 無圧縮では受信開始と同時に印刷が始まります（逐次印刷）。印刷データ送信後は
  本体が自動送信するステータスを受け取るまで他コマンドを送れません。

## ライセンス

MIT
