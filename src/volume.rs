// Volume table adapted from usb_audio.c, Copyright (c) 2020 Raspberry Pi (Trading) Ltd.
// SPDX-License-Identifier: BSD-3-Clause
use core::sync::atomic::{AtomicI16, Ordering};

pub const MIN: i16 = -90 * 256;

const GAIN: [u16; 91] = [
    0x0001, 0x0001, 0x0001, 0x0001, 0x0001, 0x0001, 0x0002, 0x0002, 0x0002, 0x0002, 0x0003, 0x0003,
    0x0004, 0x0004, 0x0005, 0x0005, 0x0006, 0x0007, 0x0008, 0x0009, 0x000a, 0x000b, 0x000d, 0x000e,
    0x0010, 0x0012, 0x0014, 0x0017, 0x001a, 0x001d, 0x0020, 0x0024, 0x0029, 0x002e, 0x0033, 0x003a,
    0x0041, 0x0049, 0x0052, 0x005c, 0x0067, 0x0074, 0x0082, 0x0092, 0x00a4, 0x00b8, 0x00ce, 0x00e7,
    0x0104, 0x0124, 0x0147, 0x016f, 0x019c, 0x01ce, 0x0207, 0x0246, 0x028d, 0x02dd, 0x0337, 0x039b,
    0x040c, 0x048a, 0x0518, 0x05b7, 0x066a, 0x0732, 0x0813, 0x090f, 0x0a2a, 0x0b68, 0x0ccc, 0x0e5c,
    0x101d, 0x1214, 0x1449, 0x16c3, 0x198a, 0x1ca7, 0x2026, 0x2413, 0x287a, 0x2d6a, 0x32f5, 0x392c,
    0x4026, 0x47fa, 0x50c3, 0x5a9d, 0x65ac, 0x7214, 0x7fff,
];

pub struct Volumes {
    levels: [AtomicI16; 2],
}

impl Volumes {
    pub const fn new() -> Self {
        Self {
            levels: [const { AtomicI16::new(0) }; 2],
        }
    }

    pub fn get(&self, channel: u8) -> Option<i16> {
        channel
            .checked_sub(1)
            .and_then(|index| self.levels.get(usize::from(index)))
            .map(|value| value.load(Ordering::Relaxed))
    }

    pub fn set(&self, channel: u8, volume: i16) -> bool {
        let Some(level) = channel
            .checked_sub(1)
            .and_then(|index| self.levels.get(usize::from(index)))
        else {
            return false;
        };
        if !(MIN..=0).contains(&volume) {
            return false;
        }
        level.store(volume, Ordering::Relaxed);
        true
    }

    pub fn gains(&self) -> [i32; 2] {
        let left = self.levels[0].load(Ordering::Relaxed);
        let right = self.levels[1].load(Ordering::Relaxed);
        [gain(left), gain(right)]
    }
}

fn gain(level: i16) -> i32 {
    GAIN[((i32::from(level) - i32::from(MIN)) / 256) as usize] as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_levels_are_independent() {
        let levels = Volumes::new();
        assert_eq!(levels.gains(), [0x7fff, 0x7fff]);
        assert!(levels.set(1, -6 * 256));
        assert_eq!(levels.get(1), Some(-6 * 256));
        assert_eq!(levels.get(2), Some(0));
        let [left, right] = levels.gains();
        assert!(left < right);
        assert!(levels.set(2, -12 * 256));
        let [new_left, new_right] = levels.gains();
        assert_eq!(new_left, left);
        assert!(new_right < new_left);
    }

    #[test]
    fn invalid_channels_and_levels_are_rejected() {
        let levels = Volumes::new();
        assert_eq!(levels.get(0), None);
        assert_eq!(levels.get(3), None);
        assert!(!levels.set(0, 0));
        assert!(!levels.set(3, 0));
        assert!(!levels.set(1, MIN - 1));
        assert!(!levels.set(2, 1));
        assert_eq!(levels.gains(), [0x7fff, 0x7fff]);
        assert!(levels.set(1, MIN));
        assert!(levels.set(2, 0));
    }
}
