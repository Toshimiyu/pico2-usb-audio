const CAPACITY: usize = 1024;
const START_LEVEL: usize = 192;

pub struct Buffer {
    frames: [u32; CAPACITY],
    head: usize,
    len: usize,
    playing: bool,
}

impl Buffer {
    pub const fn new() -> Self {
        Self {
            frames: [0; CAPACITY],
            head: 0,
            len: 0,
            playing: false,
        }
    }

    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
        self.playing = false;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn push(&mut self, frame: u32) -> bool {
        if self.len == CAPACITY {
            return false;
        }
        self.frames[(self.head + self.len) % CAPACITY] = frame;
        self.len += 1;
        true
    }

    pub fn fill(&mut self, out: &mut [u32]) {
        if !self.playing && self.len >= START_LEVEL {
            self.playing = true;
        }
        for sample in out {
            if self.playing && self.len > 0 {
                *sample = self.frames[self.head];
                self.head = (self.head + 1) % CAPACITY;
                self.len -= 1;
            } else {
                self.playing = false;
                *sample = 0;
            }
        }
    }
}

pub fn divider(sys_hz: u32, rate: u32) -> u32 {
    ((u64::from(sys_hz) * 256) / (u64::from(rate) * 64)) as u32
}

pub fn feedback(sys_hz: u32, div: u32, level: i32) -> u32 {
    let nominal = (u64::from(sys_hz) * 256 * 16384 / (64 * u64::from(div) * 1000)) as i32;
    (nominal + (START_LEVEL as i32 - level) * 8).clamp(nominal - 1638, nominal + 1638) as u32
}

pub fn pcm_frame(bytes: [u8; 4], gains: [i32; 2]) -> u32 {
    let left = i16::from_le_bytes([bytes[0], bytes[1]]) as i32;
    let right = i16::from_le_bytes([bytes[2], bytes[3]]) as i32;
    let left = ((left * gains[0]) >> 15) as i16 as u16;
    let right = ((right * gains[1]) >> 15) as i16 as u16;
    (u32::from(left) << 16) | u32::from(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divider_and_feedback_track_both_sample_rates() {
        for rate in [44_100, 48_000] {
            let div = divider(150_000_000, rate);
            let nominal = feedback(150_000_000, div, START_LEVEL as i32);
            let expected = rate * 16384 / 1000;
            assert!(nominal.abs_diff(expected) < 200);
            assert!(feedback(150_000_000, div, 0) > nominal);
            assert!(feedback(150_000_000, div, 400) < nominal);
        }
    }

    #[test]
    fn stereo_pcm_is_scaled_and_ordered_for_i2s() {
        assert_eq!(
            pcm_frame([0x00, 0x40, 0x00, 0xc0], [16384, 16384]),
            0x2000_e000
        );
        assert_eq!(pcm_frame([0x00, 0x40, 0x00, 0xc0], [0, 16384]), 0x0000_e000);
        assert_eq!(pcm_frame([0x00, 0x40, 0x00, 0xc0], [16384, 0]), 0x2000_0000);
        assert_eq!(pcm_frame([0xff, 0x7f, 0, 0x80], [0, 0]), 0);
    }

    #[test]
    fn buffer_starts_at_threshold_and_recovers_after_underrun() {
        let mut buffer = Buffer::new();
        for i in 0..START_LEVEL - 1 {
            assert!(buffer.push(i as u32 + 1));
        }
        let mut out = [1; 2];
        buffer.fill(&mut out);
        assert_eq!(out, [0, 0]);
        assert!(buffer.push(START_LEVEL as u32));
        buffer.fill(&mut out);
        assert_eq!(out, [1, 2]);
        let mut rest = [0; START_LEVEL];
        buffer.fill(&mut rest);
        assert_eq!(rest[START_LEVEL - 3], START_LEVEL as u32);
        assert_eq!(rest[START_LEVEL - 1], 0);
        buffer.clear();
        assert_eq!(buffer.len(), 0);
    }

    #[test]
    fn buffer_rejects_overflow_and_wraps() {
        let mut buffer = Buffer::new();
        for i in 0..CAPACITY {
            assert!(buffer.push(i as u32));
        }
        assert!(!buffer.push(1));
        let mut out = [0; 48];
        buffer.fill(&mut out);
        for i in 0..48 {
            assert!(buffer.push(i as u32));
        }
        assert!(!buffer.push(1));
        assert_eq!(out[47], 47);
    }
}
