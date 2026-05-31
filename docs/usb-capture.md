# USB パケットキャプチャ手順

PT-P700 との USB 通信が想定どおりに動かないとき、`usbmon` + Wireshark で
PC ↔ 本体の生バルク転送を確認できます。本書はその手順と、確認すべき
ポイントをまとめたものです。

## 過去の使用例

- **印字後の `read_status returned 0 bytes` 問題**: PT-P700 がステータス
  ブロックの間に Zero-Length Packet (ZLP) を送る挙動があり、libusb の
  `read_bulk` が `Ok(0)` を返したのを「短い読み」エラーと誤認していた。
  `transport.rs::UsbSink::read_status` で ZLP を読み飛ばすループに変更
  して解消（コミット履歴参照）。

## 手順 (Linux)

### 1. usbmon カーネルモジュールをロード

```sh
sudo modprobe usbmon
ls /sys/kernel/debug/usb/usbmon/   # 0u, 1u, ... が見えれば OK
```

### 2. プリンタが繋がっている USB バス番号を確認

```sh
lsusb -d 04f9:2061
# 例: Bus 003 Device 008: ID 04f9:2061 Brother Industries, Ltd PT-P700
```

`Bus 003` の `3` を以下で使います。

### 3. キャプチャ権限を一時付与

```sh
sudo setfacl -m u:$USER:r /dev/usbmon3   # バス番号に合わせる
```

`/dev/usbmonN` が無い場合は `sudo wireshark` で起動しても OK。

### 4. Wireshark でキャプチャ開始

```sh
wireshark -i usbmon3 -k -f "usb.device_address == 8"   # Device 番号
```

GUI から開く場合は `usbmon3` インターフェイスを選択し、Capture Filter に
`usb.device_address == 8` を入れる。

### 5. 印刷を実行

別ターミナルで CLI を実行:

```sh
target/debug/pt-p700-print testdata/asymmetric_12mm.png --tape 12
```

### 6. 確認ポイント

ラスターデータ送信の末尾 `1A` (Control-Z, 排出付き印字指令) 以降の
**本体 → PC (EP1 IN)** バルク URB を時系列で見ます:

| バイト | 名前 | 意味 |
|---|---|---|
| `[0]` | ヘッドマーク | 常に `80h` |
| `[8]` | エラー情報 1 | `01h`=メディア無し / `04h`=カッタージャム / `08h`=バッテリ弱 / `40h`=高圧アダプター |
| `[9]` | エラー情報 2 | `01h`=メディア交換 / `10h`=カバーオープン / `20h`=高温 |
| `[10]` | メディア幅 (mm) | 12mm テープなら `0Ch` |
| `[11]` | メディア種類 | `01h`=ラミ / `03h`=ノンラミ / `11h`=熱収縮 |
| `[18]` | ステータス種類 | `00h`=応答 / `01h`=印字終了 / `02h`=エラー / `06h`=フェーズ変更 |
| `[19-21]` | フェーズ種類・番号 | 印字中 / フィード等の細分 |

特に見るべきもの:

- 32 バイトの IN URB が何回・どんな順序で来ているか
- **0 バイトの IN URB (ZLP)** が挟まっていないか
- `[18]=01h` (印字終了) が必ず送られているか
- エラー時は `[18]=02h` + `[8]/[9]` のビットが立っているか

### 7. キャプチャの保存・共有

Wireshark の `File → Save As` で `.pcapng` 形式で保存し、課題が再現する
パターンを切り出して共有すると問題切り分けが速いです。

## tcpdump で取る場合 (CLI のみ)

```sh
sudo tcpdump -i usbmon3 -w pt-p700.pcap host 8
# Wireshark でファイルを開いて解析
```

`host 8` の `8` は Device 番号 (lsusb の出力)。

## Windows でやる場合

USBPcap + Wireshark の組み合わせが定番。手順は Wireshark wiki の
"USB capture setup" を参照。Brother 純正ドライバではなく WinUSB を
当てた状態でキャプチャすればコマンド列がそのまま見えます。
