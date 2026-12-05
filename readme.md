# pico2-usb-audio

[English](readme.en.md)

**USB Audio Class 1.0 firmware for Raspberry Pi Pico 2 (RP2350)**

Raspberry Pi Pico 2 を USB-DAC として使用する、実験段階の Rust ファームウェアです。ホスト PC から USB で受信した音声を、外付け DAC に I2S で出力します。

## 主な機能

- **USB オーディオ:** Embassy USB を使用した USB Audio Class 1.0 再生デバイス
- **音声形式:** 16 ビット PCM、ステレオ、44.1 kHz / 48 kHz（切替対応）
- **同期:** 非同期等時転送とフィードバックによる再生レートの同期
- **音量:** マスターミュートと左右独立の音量調整
- **I2S 出力:** PIO と DMA を使用。PICOAUDIOPACK 用のピン設定：データ GPIO 9、BCLK GPIO 10、LRCLK GPIO 11

音量の操作画面や全体音量の扱いはホスト OS に依存します。32 ビットのハイレゾ音声には対応していません。

## 開発目的と旧 C 版との違い

Raspberry Pi Pico Playground の「USB Sound Card」サンプルを Rust と Embassy USB で書き替え、RP2350 上で安定して動作するかを検証することを目的としています。標準 USB オーディオドライバーとの互換性を目指しており、Pico 2 と Windows での確認内容は下記の「動作確認状況」を参照してください。

旧 C 版の Pico SDK USB スタックを Embassy USB に置き換え、マスター音量に代えて左右独立の音量調整を実装しています。旧 C 版は現在のリポジトリには含まれていません。

このリポジトリの自作 Rust コードには、明示的な `unsafe` の使用はありません。依存ライブラリの内部では使用されています。

## 必要なハードウェア

- Raspberry Pi Pico 2（RP2350）
- I2S DAC（PCM5102 など）
- USB ケーブル

Pico と DAC の GND を共通にし、I2S のデータ、BCLK、LRCLK を上記の GPIO に接続してください。DAC の電源は使用する基板の仕様に従ってください。

## 動作確認状況

Pico 2 と Windows の組み合わせで、USB オーディオデバイスとしての認識、Windows の既定形式を 44.1 kHz / 48 kHz に設定した再生、Windows の音量・ミュート操作、再生の停止と再開を確認しています。

Windows ではドライバーキャッシュを削除して PC を再起動した後、L/R の音量スライダーが表示され、左右それぞれのスライダー操作に音量が反応することを確認しました。長時間再生や他のホストでの動作は未検証です。ファームウェアはバッファーオーバーランなどのエラー時に停止する実装のため、実用する前にお使いの環境で確認してください。

## ビルド方法

Rust と Cargo をインストールし、リポジトリのルートでターゲットを追加してビルドします。Windows では Rust のホスト向けビルドツールチェーンも必要です。

```powershell
rustup target add thumbv8m.main-none-eabihf
cargo build --release
```

生成された ELF を `picotool` で UF2 に変換し、`target\release\pico2-usb-audio.uf2` に保存します。以下は `picotool` にパスが通っている場合の PowerShell コマンドです。

```powershell
New-Item -ItemType Directory -Force target\release | Out-Null
picotool uf2 convert target\thumbv8m.main-none-eabihf\release\pico2-usb-audio -t elf target\release\pico2-usb-audio.uf2
```

Pico 2 を BOOTSEL モードで接続し、生成された `pico2-usb-audio.uf2` を表示されたドライブにコピーすると書き込めます。書き込みにより Pico 上の既存ファームウェアは置き換わります。

## プロジェクト構成

- `src\main.rs`: エントリーポイントと初期化
- `src\usb.rs`: USB Audio Class 処理
- `src\audio.rs`、`src\stream.rs`、`src\volume.rs`: I2S 出力、音声バッファー、音量処理
- `Cargo.toml`、`Cargo.lock`、`.cargo\config.toml`、`build.rs`、`memory.x`: 依存関係とビルド設定

## ライセンス

BSD-3-Clause（Raspberry Pi Pico SDK のサンプルと同じ）

元の C 版に含まれていた LUFA のライセンス表記は `lufa\LICENSE.TXT` に保持しています。

コード改変:
- Toshimiyu（2026/12/05、Copilot の支援を受けて Rust 化）
