# Pico 2 USB Sound Card Playground（スタンドアロン版）

[English](readme.en.md)

Raspberry Pi Pico 2 を USB-DAC として使用するプロジェクトです。Raspberry Pi Pico Playground の「USB Sound Card」サンプルを基にした C 版と、実験段階の Rust 版が含まれています。

## 概要

ホスト PC から USB で受信した音声を、外付け DAC に I2S で出力します。

- **マイコン:** RP2350（Cortex-M33）
- **音声形式:** 16 ビット PCM、ステレオ、44.1 kHz / 48 kHz
- **I2S 出力:** データ GPIO 9、BCLK GPIO 10、LRCLK GPIO 11
- **C 版 USB スタック:** Pico SDK の `pico_usb_device`
- **Rust 版 USB スタック:** Embassy USB

Rust 版は USB Audio Class 1.0 の再生デバイスとして動作し、等時転送とフィードバック、マスターミュート、左右別音量、サンプルレート切替を実装しています。音量の操作画面や全体音量の扱いはホスト OS に依存します。I2S 出力には PIO と DMA を使用します。32 ビットのハイレゾ音声には対応していません。

## 必要なハードウェア

- Raspberry Pi Pico 2（RP2350）
- I2S DAC（PCM5102 など）
- USB ケーブル

Pico と DAC の GND を共通にし、I2S のデータ、BCLK、LRCLK を上記の GPIO に接続してください。DAC の電源は使用する基板の仕様に従ってください。

## 動作確認状況

Pico 2 と Windows の組み合わせで、USB オーディオデバイスとしての認識、Windows の既定形式を 44.1 kHz / 48 kHz に設定した再生、Windows の音量・ミュート操作、再生の停止と再開を確認しています。

Windows ではドライバーキャッシュを削除して PC を再起動した後、L/R の音量スライダーが表示され、左右それぞれのスライダー操作に音量が反応することを確認しました。長時間再生や他のホストでの動作は未検証です。Rust 版はバッファーオーバーランなどのエラー時に停止する実装のため、実用する前にお使いの環境で確認してください。

## ビルド方法

### 実験段階の Rust ファームウェア

Rust と Cargo をインストールし、リポジトリのルートでターゲットを追加してビルドします。Windows では Rust のホスト向けビルドツールチェーンも必要です。

```powershell
rustup target add thumbv8m.main-none-eabihf
cargo build --release
```

生成された ELF を `picotool` で UF2 に変換します。以下は `picotool` にパスが通っている場合の PowerShell コマンドです。

```powershell
picotool uf2 convert target\thumbv8m.main-none-eabihf\release\pico2-usb-audio -t elf target\thumbv8m.main-none-eabihf\release\pico2-usb-audio.uf2
```

Pico 2 を BOOTSEL モードで接続し、生成された `pico2-usb-audio.uf2` を表示されたドライブにコピーすると書き込めます。書き込みにより Pico 上の既存ファームウェアは置き換わります。

### 既存の C ファームウェア

1. Pico SDK と C/C++ ビルドツールをインストールし、環境変数 `PICO_SDK_PATH` を設定します。Pico SDK 2.3.1 を使用したビルドを確認しています。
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
- `src\audio.rs`、`src\stream.rs`、`src\volume.rs`: Rust 版の I2S 出力、音声バッファー、音量処理
- `Cargo.toml`、`.cargo\config.toml`、`memory.x`: Rust 版の依存関係とビルド設定
- `usb_sound_card.c`: C 版のエントリーポイントとハードウェア初期化
- `usb_audio.c` / `usb_audio.h`: C 版の USB Audio Class（UAC）処理
- `usb_descriptors.c` / `usb_descriptors.h`: C 版の USB デバイス・設定ディスクリプター
- `CMakeLists.txt`、`lib\`: C 版のビルド設定とライブラリ

## ライセンス

BSD-3-Clause（Raspberry Pi Pico SDK のサンプルと同じ）

コード改変:
- Simon BEIMEL（2026 年、Gemini の支援を受けて変更）
- Toshimiyu（2026/12/05、Copilot の支援を受けて Rust 化）
