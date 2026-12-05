# pico2-usb-audio

[日本語](readme.md)

**USB Audio Class 1.0 firmware for Raspberry Pi Pico 2 (RP2350)**

This experimental Rust firmware turns a Raspberry Pi Pico 2 into a USB-DAC, outputting audio received from a host PC to an external DAC via I2S.

## Features
- **USB audio:** USB Audio Class 1.0 playback device using Embassy USB
- **Audio format:** 16-bit stereo PCM, switchable between 44.1 kHz and 48 kHz
- **Synchronization:** asynchronous isochronous transfers with playback-rate feedback
- **Volume:** master mute and independent left/right volume controls
- **I2S output:** PIO and DMA; pin assignment configured for PICOAUDIOPACK: data GPIO 9, BCLK GPIO 10, LRCLK GPIO 11

The host OS determines the volume controls shown and how overall volume is handled. 32-bit high-resolution audio is not supported.

## Purpose and differences from the original C version
This project rewrites the Raspberry Pi Pico Playground "USB Sound Card" example using Rust and Embassy USB to evaluate its stability on the RP2350. It aims for compatibility with standard USB audio drivers; see the validation status below for what has been tested on Pico 2 and Windows.

The firmware replaces the original C version's Pico SDK USB stack with Embassy USB and provides independent left/right volume controls instead of master volume. The original C version is no longer included in this repository.

The Rust code in this repository contains no explicit uses of `unsafe`. Dependencies do use `unsafe` internally.

## Hardware Requirements
- **Raspberry Pi Pico 2** (RP2350)
- An I2S DAC (e.g., PCM5102 or similar)
- USB Cable

Connect Pico and DAC ground together and connect the I2S data, BCLK and LRCLK pins listed above. Power the DAC according to its board specifications.

## Validation status
On Pico 2 and Windows, USB audio enumeration, playback with Windows set to 44.1 kHz and 48 kHz, Windows volume and mute, playback restart, and audible response to independent left/right slider adjustments have been confirmed. The left/right volume sliders appeared after clearing the driver cache and restarting Windows. Sustained streaming and other hosts remain untested. The firmware halts on errors such as buffer overruns, so test it on your setup before relying on it.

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
`src/main.rs`, `src/usb.rs`, `src/audio.rs`, `src/stream.rs` and `src/volume.rs`: Rust firmware entry point, USB audio, I2S, buffering and volume.

`Cargo.toml`, `Cargo.lock`, `.cargo/config.toml`, `build.rs` and `memory.x`: dependencies and build configuration.

## License
BSD-3-Clause (consistent with Raspberry Pi Pico SDK examples)

The LUFA license notice from the original C version is retained in `lufa/LICENSE.TXT`.

Code modifications:
- Toshimiyu (Rust port with Copilot assistance on 2026-12-05)
