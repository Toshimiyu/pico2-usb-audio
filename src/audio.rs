// PIO program adapted from pico_audio_i2s, Copyright (c) 2020 Raspberry Pi (Trading) Ltd.
// SPDX-License-Identifier: BSD-3-Clause
use core::sync::atomic::Ordering;
use embassy_rp::peripherals::{DMA_CH0, PIN_9, PIN_10, PIN_11, PIO0};
use embassy_rp::pio::{Config, Direction, FifoJoin, Pio, ShiftConfig, ShiftDirection};
use embassy_rp::{Peri, clocks};
use embassy_time::Instant;
use fixed::types::U24F8;

use crate::{ACTIVE, AUDIO, Irqs, SAMPLE_RATE, mute, stream, usb};

pub fn divider(rate: u32) -> u32 {
    crate::stream::divider(clocks::clk_sys_freq(), rate)
}

pub async fn output(
    pio: Peri<'static, PIO0>,
    mut dma: Peri<'static, DMA_CH0>,
    data: Peri<'static, PIN_9>,
    bclk: Peri<'static, PIN_10>,
    lrclk: Peri<'static, PIN_11>,
    started_at: Instant,
) {
    let Pio {
        mut common,
        mut sm0,
        ..
    } = Pio::new(pio, Irqs);
    let data = common.make_pio_pin(data);
    let bclk = common.make_pio_pin(bclk);
    let lrclk = common.make_pio_pin(lrclk);
    let program = embassy_rp::pio::program::pio_asm!(
        ".side_set 2",
        "set x, 14 side 0b01",
        "left:",
        "out pins, 1 side 0b00",
        "jmp x-- left side 0b01",
        "out pins, 1 side 0b10",
        "set x, 14 side 0b11",
        "right:",
        "out pins, 1 side 0b10",
        "jmp x-- right side 0b11",
        "out pins, 1 side 0b00",
    );
    let program = common.load_program(&program.program);
    let mut config = Config::default();
    config.use_program(&program, &[&bclk, &lrclk]);
    config.set_out_pins(&[&data]);
    config.shift_out = ShiftConfig {
        threshold: 32,
        direction: ShiftDirection::Left,
        auto_fill: true,
    };
    config.fifo_join = FifoJoin::TxOnly;
    let mut current_rate = SAMPLE_RATE.load(Ordering::Relaxed);
    config.clock_divider = U24F8::from_bits(divider(current_rate));
    sm0.set_config(&config);
    sm0.set_pin_dirs(Direction::Out, &[&data, &bclk, &lrclk]);
    sm0.set_enable(true);

    let mut samples = [0u32; 48];
    loop {
        let rate = SAMPLE_RATE.load(Ordering::Relaxed);
        if current_rate != rate {
            sm0.set_clock_divider(U24F8::from_bits(divider(rate)));
            current_rate = rate;
        }
        critical_section::with(|cs| {
            let mut buffer = AUDIO.borrow(cs).borrow_mut();
            if ACTIVE.load(Ordering::Relaxed) {
                buffer.fill(&mut samples);
            } else {
                buffer.clear();
                samples.fill(0);
            }
        });
        let elapsed_us = Instant::now()
            .saturating_duration_since(started_at)
            .as_micros();
        let gains = mute::apply_startup_mute(usb::gains(), elapsed_us);
        for sample in &mut samples {
            *sample = stream::scale_frame(*sample, gains);
        }
        sm0.tx().dma_push(dma.reborrow(), &samples, false).await;
    }
}
