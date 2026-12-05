# Pico 2 USB Sound Card Playground（スタンドアロン版）

[English](readme.md)

このリポジトリには、Raspberry Pi Pico Playground の「USB Sound Card」サンプルをスタンドアロンプロジェクトとして切り出し、RP2350（Raspberry Pi Pico 2）向けに設定した C 版と、実験段階の Rust 版が含まれています。

## 概要

Raspberry Pi Pico 2 を USB-DAC として使用し、ホスト PC から受信した音声を I2S で出力します。

- **マイコン:** RP2350（Cortex-M33）
- **音声形式:** 16 ビット PCM、ステレオ、44.1 kHz / 48 kHz
- **I2S 出力:** データ GPIO 9、BCLK GPIO 10、LRCLK GPIO 11
- **C 版 USB スタック:** Pico SDK の `pico_usb_device`
- **Rust 版 USB スタック:** Embassy USB

## 必要なハードウェア

- Raspberry Pi Pico 2（RP2350）
- I2S DAC（PCM5102 など）
- USB ケーブル

## ビルド方法

### 実験段階の Rust ファームウェア

Pico 2 と Windows の組み合わせで、USB オーディオデバイスとしての認識、44.1 kHz / 48 kHz での再生、Windows の音量・ミュート操作、再生の停止と再開を確認しています。長時間再生や他のホストでの動作は未検証です。検証中は C 版も利用できます。

Rust をインストールし、ターゲットを追加してビルドします。

```powershell
rustup target add thumbv8m.main-none-eabihf
cargo build --release
```

`picotool` を使って ELF を UF2 に変換します。

```powershell
picotool uf2 convert target\thumbv8m.main-none-eabihf\release\pico2-usb-audio -t elf target\thumbv8m.main-none-eabihf\release\pico2-usb-audio.uf2
```

Rust 版でも I2S のデータに GPIO 9、BCLK に GPIO 10、LRCLK に GPIO 11 を使用します。実用する前に、お使いの環境で長時間再生を確認してください。

### 既存の C ファームウェア

1. Pico SDK 2.0.0 以降をインストールし、環境変数 `PICO_SDK_PATH` を設定します。
2. ビルドディレクトリを作成して移動します。
   ```powershell
   mkdir build
   cd build
   ```
3. RP2350 向けに CMake を設定してビルドします。
   ```powershell
   cmake -DPICO_BOARD=pico2 ..
   cmake --build .
   ```

## プロジェクト構成

- `src\main.rs`: Rust 版のエントリーポイントと初期化
- `src\usb.rs`: Rust 版の USB Audio Class 処理
- `src\audio.rs`、`src\stream.rs`: Rust 版の I2S 出力と音声バッファー
- `usb_sound_card.c`: C 版のエントリーポイントとハードウェア初期化
- `usb_audio.c` / `usb_audio.h`: C 版の USB Audio Class（UAC）処理
- `usb_descriptors.c` / `usb_descriptors.h`: C 版の USB デバイス・設定ディスクリプター

## 注記

- この「Playground」サンプルは、32 ビットのハイレゾ対応や別の USB スタックなど、より高度な実装に進むための 16 ビットのベースラインです。
- 2026 年に Simon BEIMEL が Gemini（Google AI）の支援を受けて変更しました。
- 2026/12/05 に Toshimiyu が Copilot の支援を受けて Rust 化しました。

## ライセンス

BSD-3-Clause（Raspberry Pi Pico SDK のサンプルと同じ）
