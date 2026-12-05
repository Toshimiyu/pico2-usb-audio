# pico2-usb-audio

[日本語](readme.md)

**USB Audio Class 1.0 firmware for Raspberry Pi Pico 2 (RP2350)**

This experimental Rust firmware turns a Raspberry Pi Pico 2 into a USB-DAC, outputting audio received from a host PC to an external DAC via I2S.

## Features
- **USB audio:** USB Audio Class 1.0 playback device using Embassy USB
- **Audio format:** 16-bit stereo PCM, switchable between 44.1 kHz and 48 kHz
- **Synchronization:** asynchronous isochronous transfers with playback-rate feedback
- **Volume:** master and independent left/right mute, plus independent left/right volume controls
- **I2S output:** PIO and DMA; pin assignment configured for PICOAUDIOPACK: data GPIO 9, BCLK GPIO 10, LRCLK GPIO 11

Master mute silences both channels without changing their individual mute settings. The host OS determines which mute and volume controls are shown and how overall volume is handled. 32-bit high-resolution audio is not supported.

After power-on or Pico reset, I2S audio is muted for 7 seconds from firmware initialization. Reception and playback buffering continue during this period, and audio remaining in the buffer may be output after the mute ends. Afterwards, the host's mute and volume settings apply. USB reconnection and sample-rate changes do not restart the timer.

## Purpose and differences from the original C version
This project rewrites the Raspberry Pi Pico Playground "USB Sound Card" example using Rust and Embassy USB to evaluate its stability on the RP2350. It aims for compatibility with standard USB audio drivers; see the validation status below for what has been tested on Pico 2 and Windows.

The firmware replaces the original C version's Pico SDK USB stack with Embassy USB and provides independent left/right volume controls instead of master volume. The original C version is no longer included in this repository.

The project's own Rust firmware code contains no explicit uses of `unsafe`. Dependencies do use `unsafe` internally.

## USB descriptor validation
The device descriptor dump supplied before adding individual channel mute was checked against the [USB Audio Class 1.0 specification](https://www.usb.org/sites/default/files/audio10.pdf) and [audio data formats specification](https://www.usb.org/sites/default/files/frmts10.pdf), including stereo topology, volume and mute, sample rates, and the asynchronous data and feedback endpoints. Feedback values are updated no more frequently than the descriptor's `bRefresh` period of 4 ms; their timing relative to USB frames has not been verified on hardware.

A local Embassy USB patch rejects Device Qualifier requests for the full-speed-only Pico 2, which had incorrectly answered them as a USB 2.0 device. A descriptor dump from the updated device shows that the Device Qualifier could not be retrieved and identifies the device as full-speed only. USB certification testing has not been performed.

The AS descriptor currently reports `bDelay` as 1 ms, but the implementation's buffer level varies and does not guarantee the fixed delay and sample-accurate synchronization required by the specification. Full UAC1 compliance has not been established.

## Feedback control
The stereo audio ring holds 4096 frames; the playback start threshold and feedback target are both 2048 frames (50%). Startup requires approximately 46 ms at 44.1 kHz or 43 ms at 48 kHz of buffered audio. Short sounds may end before the buffer reaches the start threshold.

The level filter is initialized from the actual buffer level after preparing the first playback DMA block. Rate-proportional proportional gain and conditional integration control the buffer level. During stable playback, a clock offset is estimated from a 30-second window following a 5-second warmup and used to seed the integrator on subsequent streams and rate changes. Unreliable measurements are rejected; estimates are invalidated on USB reset or disconnect and expire after one hour stopped. Suspension discards the partial measurement window.

This controller is adapted from Pico2_UAC12_USBDDC. During playback, received USB frames are measured every 250 ms using the local timer; 1% of the difference between the measured host rate and the previous feedback rate is added to the proportional term. Valid-length frames dropped because the ring is full are included in the received count. Receive errors, stream stops or changes, suspension, USB reset, observation gaps or receive interruptions over 20 ms discard the measurement; correction remains disabled until a new window completes. The measurement is not USB SOF-based and includes jitter from host packet timing and task scheduling.

## Hardware Requirements
- **Raspberry Pi Pico 2** (RP2350)
- An I2S DAC (e.g., PCM5102 or similar)
- USB Cable

Connect Pico and DAC ground together and connect the I2S data, BCLK and LRCLK pins listed above. Power the DAC according to its board specifications.

## Validation status
On Pico 2 and Windows, USB audio enumeration, playback with Windows set to 44.1 kHz and 48 kHz, Windows volume and mute, playback restart, and audible response to independent left/right slider adjustments have been confirmed. The left/right volume sliders appeared after clearing the driver cache and restarting Windows. These checks were performed before the receive-error and volume-processing changes.

The firmware with host-rate correction, before startup mute was added, was tested on hardware; sample-rate switching produced no audible clicks or dropouts. The firmware with startup mute was also flashed and tested on hardware without issues. Sustained streaming and other hosts remain unverified. Unexpected panics still halt the firmware, so test it on your setup before relying on it.

The descriptors, host OS controls and actual mute behavior have not been verified on hardware since individual channel mute was added.

## Receive error diagnostics
Packets with invalid lengths or insufficient space in the audio buffer are dropped whole and reception continues. On a USB receive buffer overflow, the firmware does not halt; it waits for USB reconfiguration before retrying reception. Stopping and restarting playback or reconnecting USB may be necessary.

With a debug probe connected to the Pico 2 and the debug symbols from the built ELF, inspect `pico2_usb_audio::usb::RECEIVE_STATS`: `invalid_packets` counts invalid lengths, `dropped_packets` counts packets dropped for insufficient audio buffer space, and `receive_overflows` counts USB receive overflows. Consecutive retries of the same overflow count as one occurrence. Counters reset on power-up or Pico reset and wrap to zero after the 32-bit limit. They are not exposed through normal USB audio controls.

## How to Build
Install Rust and Cargo, add the target, and build from the repository root. Windows also needs a host build toolchain:

```bash
rustup target add thumbv8m.main-none-eabihf
cargo build --release
```

Convert the ELF to `target\release\pico2-usb-audio.uf2` with `picotool` on the PATH (PowerShell):

```powershell
New-Item -ItemType Directory -Force target\release | Out-Null
picotool uf2 convert target\thumbv8m.main-none-eabihf\release\pico2-usb-audio -t elf target\release\pico2-usb-audio.uf2
```

Connect the Pico 2 in BOOTSEL mode and copy the UF2 to its drive. This replaces the existing firmware.

## Project Structure
`src/main.rs`, `src/usb.rs`, `src/audio.rs`, `src/stream.rs`, `src/feedback.rs`, `src/mute.rs` and `src/volume.rs`: Rust firmware entry point, USB audio, I2S, buffering, feedback, mute and volume.

`Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, `build.rs` and `memory.x`: dependencies and build configuration.

## License
BSD-3-Clause and MIT (feedback control)

Legacy LUFA license text is retained in `LICENSE-LUFA` for historical reference. The current firmware does not directly use LUFA source code.
The locally patched Embassy USB 0.5.1 dependency is distributed under MIT OR Apache-2.0; its license texts are in `vendor/embassy-usb/`.
Feedback control is adapted from Toshimiyu's Pico2_UAC12_USBDDC (MIT); see `LICENSE-MIT-feedback`.

Code modifications:
- Toshimiyu (Rust port with Copilot assistance on 2026-12-05)
