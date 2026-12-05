# pico2-usb-audio

[English](readme.en.md)

**USB Audio Class 1.0 firmware for Raspberry Pi Pico 2 (RP2350)**

Raspberry Pi Pico 2 を USB-DAC として使用する、実験段階の Rust ファームウェアです。ホスト PC から USB で受信した音声を、外付け DAC に I2S で出力します。

## 主な機能

- **USB オーディオ:** Embassy USB を使用した USB Audio Class 1.0 再生デバイス
- **音声形式:** 16 ビット PCM、ステレオ、44.1 kHz / 48 kHz（切替対応）
- **同期:** 非同期等時転送とフィードバックによる再生レートの同期
- **音量:** マスター・左右独立のミュートと左右独立の音量調整
- **I2S 出力:** PIO と DMA を使用。PICOAUDIOPACK 用のピン設定：データ GPIO 9、BCLK GPIO 10、LRCLK GPIO 11

マスターミュートは両チャンネルに適用され、解除後も左右それぞれのミュート設定は保持されます。ミュート・音量の操作画面や全体音量の扱いはホスト OS に依存します。32 ビットのハイレゾ音声には対応していません。

## 開発目的と旧 C 版との違い

Raspberry Pi Pico Playground の「USB Sound Card」サンプルを Rust と Embassy USB で書き替え、RP2350 上で安定して動作するかを検証することを目的としています。標準 USB オーディオドライバーとの互換性を目指しており、Pico 2 と Windows での確認内容は下記の「動作確認状況」を参照してください。

旧 C 版の Pico SDK USB スタックを Embassy USB に置き換え、マスター音量に代えて左右独立の音量調整を実装しています。旧 C 版は現在のリポジトリには含まれていません。

このリポジトリの自作 Rust コードには、明示的な `unsafe` の使用はありません。依存ライブラリの内部では使用されています。

## USB ディスクリプターの確認状況

左右個別のミュート追加前に提供された実機ダンプを [USB Audio Class 1.0 仕様](https://www.usb.org/sites/default/files/audio10.pdf)および[音声データ形式仕様](https://www.usb.org/sites/default/files/frmts10.pdf)と照合し、ステレオ構成、音量・ミュート、サンプルレート、非同期データ端点とフィードバック端点の設定を確認しました。フィードバック値の更新間隔はディスクリプターの `bRefresh`（4 ms）以上としていますが、USB フレームとのタイミングは実機で未検証です。

Full-Speed 専用の Pico 2 が USB 2.0 の Device Qualifier 要求に応答していた問題は、取り込んだ Embassy USB の修正版で要求を拒否するようにしています。修正後の実機ダンプでは Device Qualifier の取得が失敗し、Full-Speed 専用と表示されることを確認しました。USB 認証試験は未実施です。

AS ディスクリプターの `bDelay` は現在 1 ms を示しますが、実装のバッファー量は変動し、仕様が求める固定遅延とサンプル精度の同期は保証できていません。完全な UAC1 仕様適合は未確認です。

## フィードバック制御

ステレオ音声リングは 4096 フレームで、再生開始水位とフィードバック目標は 50% の 2048 フレームです。再生開始時には約 46 ms（44.1 kHz）または約 43 ms（48 kHz）分の音声を蓄積します。短い音声では、蓄積が完了する前に再生が終了する場合があります。

再生開始後の最初の DMA ブロック準備後の水位でフィルターを初期化し、サンプルレートに比例する比例ゲインと条件付き積分で水位を制御します。安定した再生では、5 秒のウォームアップ後の 30 秒間からクロック差を推定し、後続ストリームやレート変更時の積分初期値に使用します。異常な観測は採用せず、USB リセット・切断時または停止から 1 時間経過後は推定値を破棄します。サスペンド時は測定途中の区間を破棄します。

制御方式は Pico2_UAC12_USBDDC を参考にしています。再生中の USB 受信フレームをローカルタイマーで 250 ms ごとに測定し、受信レートと前回のフィードバックレートの差の 1% を比例項に加えます。リング満杯で破棄された正常長のフレームも受信数に含めます。受信異常、ストリームの停止・切り替え、サスペンド、USB リセット、20 ms を超える観測間隔または受信途絶では測定値を破棄し、新しい測定が完了するまで補正を使いません。測定は USB SOF 基準ではなく、ホストのパケット送信周期やタスクの実行タイミングによる揺らぎを含みます。

## 必要なハードウェア

- Raspberry Pi Pico 2（RP2350）
- I2S DAC（PCM5102 など）
- USB ケーブル

Pico と DAC の GND を共通にし、I2S のデータ、BCLK、LRCLK を上記の GPIO に接続してください。DAC の電源は使用する基板の仕様に従ってください。

## 動作確認状況

Pico 2 と Windows の組み合わせで、USB オーディオデバイスとしての認識、Windows の既定形式を 44.1 kHz / 48 kHz に設定した再生、Windows の音量・ミュート操作、再生の停止と再開を確認しています。

Windows ではドライバーキャッシュを削除して PC を再起動した後、L/R の音量スライダーが表示され、左右それぞれのスライダー操作に音量が反応することを確認しました。これらは受信エラー処理と音量処理の改善前の確認結果です。

ホスト受信レート補正を追加したファームウェアの実機動作を確認し、サンプリング周波数の切り替え時にもプツ音や音切れがないことを確認しました。長時間再生や他のホストでの動作は未確認です。予期しないパニックではファームウェアが停止するため、実用する前にお使いの環境で確認してください。

左右個別のミュートを追加した後のディスクリプター、ホスト OS での操作画面、実際のミュート動作は未検証です。

## 受信エラーの診断

不正な長さのパケットや音声バッファーに入りきらないパケットは、丸ごと破棄して受信を続けます。USB 受信バッファーのオーバーフローではファームウェア全体を停止せず、USB の再設定を待って受信を再試行します。再生の停止・再開や USB の再接続が必要になる場合があります。

デバッグプローブで Pico 2 に接続し、ビルド時の ELF のデバッグシンボルを使うと、`pico2_usb_audio::usb::RECEIVE_STATS` の各カウンターを確認できます。`invalid_packets` は不正長、`dropped_packets` は音声バッファーの空き不足、`receive_overflows` は USB 受信オーバーフローの発生回数です。連続する同一の受信オーバーフローは１回として数えます。カウンターは電源投入時または Pico のリセット時に初期化され、32 ビットの上限を超えると 0 に戻ります。通常の USB オーディオ操作からは参照できません。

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
- `src\audio.rs`、`src\stream.rs`、`src\feedback.rs`: I2S 出力、音声バッファー、フィードバック制御
- `src\mute.rs`、`src\volume.rs`: ミュートと音量処理
- `Cargo.toml`、`Cargo.lock`、`.cargo\config.toml`、`build.rs`、`memory.x`: 依存関係とビルド設定

## ライセンス

BSD-3-Clause および MIT（フィードバック制御）

旧版の LUFA ライセンス表記は、履歴参照用に `LICENSE-LUFA` に保持しています。現在のファームウェアは LUFA のソースコードを直接使用していません。
ローカルで修正した依存ライブラリ Embassy USB 0.5.1 は MIT OR Apache-2.0 で提供され、ライセンス本文は `vendor\embassy-usb\` にあります。
フィードバック制御は Toshimiyu の Pico2_UAC12_USBDDC（MIT）を参考にしています。ライセンス本文は `LICENSE-MIT-feedback` にあります。

コード改変:
- Toshimiyu（2026/12/05、Copilot の支援を受けて Rust 化）
