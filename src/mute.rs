use core::sync::atomic::{AtomicBool, Ordering};

const STARTUP_MUTE_US: u64 = 7_000_000;

pub fn apply_startup_mute(gains: [i32; 2], elapsed_us: u64) -> [i32; 2] {
    if elapsed_us < STARTUP_MUTE_US {
        [0, 0]
    } else {
        gains
    }
}

pub struct Mutes {
    channels: [AtomicBool; 3],
}

impl Mutes {
    pub const fn new() -> Self {
        Self {
            channels: [const { AtomicBool::new(false) }; 3],
        }
    }

    pub fn get(&self, channel: u8) -> Option<bool> {
        self.channels
            .get(usize::from(channel))
            .map(|muted| muted.load(Ordering::Relaxed))
    }

    pub fn set(&self, channel: u8, muted: bool) -> bool {
        let Some(value) = self.channels.get(usize::from(channel)) else {
            return false;
        };
        value.store(muted, Ordering::Relaxed);
        true
    }

    pub fn apply(&self, gains: [i32; 2]) -> [i32; 2] {
        let master = self.channels[0].load(Ordering::Relaxed);
        [
            if master || self.channels[1].load(Ordering::Relaxed) {
                0
            } else {
                gains[0]
            },
            if master || self.channels[2].load(Ordering::Relaxed) {
                0
            } else {
                gains[1]
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_mute_expires_after_seven_seconds_without_changing_host_mutes() {
        let mutes = Mutes::new();
        assert!(mutes.set(1, true));
        assert_eq!(apply_startup_mute(mutes.apply([1000, 2000]), 0), [0, 0]);
        assert_eq!(
            apply_startup_mute(mutes.apply([1000, 2000]), 6_999_999),
            [0, 0]
        );
        assert_eq!(
            apply_startup_mute(mutes.apply([1000, 2000]), 7_000_000),
            [0, 2000]
        );
        assert_eq!(mutes.get(0), Some(false));
        assert_eq!(mutes.get(1), Some(true));
        assert_eq!(mutes.get(2), Some(false));
        assert!(mutes.set(1, false));
        assert_eq!(
            apply_startup_mute(mutes.apply([1000, 2000]), 7_000_000),
            [1000, 2000]
        );
        assert!(mutes.set(0, true));
        assert_eq!(
            apply_startup_mute(mutes.apply([1000, 2000]), 7_000_001),
            [0, 0]
        );
    }

    #[test]
    fn channel_mutes_are_independent_and_preserve_gains() {
        let mutes = Mutes::new();
        let gains = [1000, 2000];
        assert_eq!(mutes.apply(gains), gains);
        assert!(mutes.set(1, true));
        assert_eq!(mutes.get(1), Some(true));
        assert_eq!(mutes.get(2), Some(false));
        assert_eq!(mutes.apply(gains), [0, 2000]);
        assert!(mutes.set(2, true));
        assert_eq!(mutes.apply(gains), [0, 0]);
        assert!(mutes.set(1, false));
        assert_eq!(mutes.apply(gains), [1000, 0]);
        assert!(mutes.set(2, false));
        assert_eq!(mutes.apply(gains), gains);
    }

    #[test]
    fn master_mute_overrides_but_does_not_change_channel_mutes() {
        let mutes = Mutes::new();
        assert!(mutes.set(1, true));
        assert!(mutes.set(0, true));
        assert_eq!(mutes.get(0), Some(true));
        assert_eq!(mutes.apply([1000, 2000]), [0, 0]);
        assert!(mutes.set(0, false));
        assert_eq!(mutes.get(1), Some(true));
        assert_eq!(mutes.apply([1000, 2000]), [0, 2000]);
    }

    #[test]
    fn invalid_channels_are_rejected_without_changing_state() {
        let mutes = Mutes::new();
        assert_eq!(mutes.get(3), None);
        assert_eq!(mutes.get(u8::MAX), None);
        assert!(!mutes.set(3, true));
        assert!(!mutes.set(u8::MAX, true));
        assert_eq!(mutes.apply([1000, 2000]), [1000, 2000]);
    }
}
