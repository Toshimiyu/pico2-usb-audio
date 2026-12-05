# Pico 2 USB Sound Card Playground (Standalone)

[日本語](readme.md)

This project turns a Raspberry Pi Pico 2 into a USB-DAC. It includes a C version based on the Raspberry Pi Pico Playground "USB Sound Card" example and an experimental Rust version.

## Overview
Audio received from a host PC over USB is output to an external DAC via I2S.

- **Core:** RP2350 (Cortex-M33)
- **Audio Format:** 16-bit PCM Stereo @ 44.1kHz / 48kHz
- **Output:** I2S (Data: GPIO 9, BCLK: GPIO 10, LRCLK: GPIO 11)
- **C USB stack:** Pico SDK `pico_usb_device`
- **Rust USB stack:** Embassy USB

The Rust firmware implements a USB Audio Class 1.0 playback device with isochronous transfers, feedback, master mute, independent left/right volume, and sample-rate switching. The host OS determines the volume controls shown and how overall volume is handled. It uses PIO and DMA for I2S output. 32-bit high-resolution audio is not supported.

## Hardware Requirements
- **Raspberry Pi Pico 2** (RP2350)
- An I2S DAC (e.g., PCM5102 or similar)
- USB Cable

Connect Pico and DAC ground together and connect the I2S data, BCLK and LRCLK pins listed above. Power the DAC according to its board specifications.

## Validation status
On Pico 2 and Windows, USB audio enumeration, playback with Windows set to 44.1 kHz and 48 kHz, Windows volume and mute, playback restart, and audible response to independent left/right slider adjustments have been confirmed. The left/right volume sliders appeared after clearing the driver cache and restarting Windows. Sustained streaming and other hosts remain untested. The Rust firmware halts on errors such as buffer overruns, so test it on your setup before relying on it.

## How to Build
### Experimental Rust firmware

Install Rust and Cargo, add the target, and build from the repository root. Windows also needs a host build toolchain:

```bash
rustup target add thumbv8m.main-none-eabihf
cargo build --release
```

Convert the ELF to UF2 with `picotool` on the PATH (PowerShell):

```powershell
picotool uf2 convert target\thumbv8m.main-none-eabihf\release\pico2-usb-audio -t elf target\thumbv8m.main-none-eabihf\release\pico2-usb-audio.uf2
```

Connect the Pico 2 in BOOTSEL mode and copy the UF2 to its drive. This replaces the existing firmware.

### Existing C firmware

1. Install the Pico SDK and C/C++ build tools and set `PICO_SDK_PATH`. A build using Pico SDK 2.3.1 has been confirmed.
2. Create a build directory:
   ```bash
   mkdir build
   cd build
   ```
3. Initialize CMake for the RP2350:
   ```bash
   cmake -DPICO_BOARD=pico2 ..
   cmake --build .
   ```

## Project Structure
`src/main.rs`, `src/usb.rs`, `src/audio.rs`, `src/stream.rs` and `src/volume.rs`: Rust firmware entry point, USB audio, I2S, buffering and volume.

`Cargo.toml`, `.cargo/config.toml` and `memory.x`: Rust dependencies and build configuration.

usb_sound_card.c: The main entry point and hardware initialization.

usb_audio.c / .h: Decoupled USB Audio Class (UAC) handling logic.

usb_descriptors.c / .h: USB device and configuration descriptors.

`CMakeLists.txt` and `lib/`: C build configuration and libraries.

## License
BSD-3-Clause (consistent with Raspberry Pi Pico SDK examples)

Code modifications:
- Simon BEIMEL (2026, with Gemini assistance)
- Toshimiyu (Rust port with Copilot assistance on 2026-12-05)
