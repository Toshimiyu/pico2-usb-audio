use core::sync::atomic::{AtomicU32, Ordering};

const CAPACITY: usize = 4096;
pub const START_LEVEL: usize = CAPACITY / 2;

#[derive(Debug, PartialEq, Eq)]
pub enum PacketError {
    InvalidLength,
    BufferFull,
}

pub struct Buffer {
    frames: [u32; CAPACITY],
    head: usize,
    len: usize,
    playing: bool,
    generation: u32,
}

impl Buffer {
    pub const fn new() -> Self {
        Self {
            frames: [0; CAPACITY],
            head: 0,
            len: 0,
            playing: false,
            generation: 0,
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

    pub fn playing(&self) -> bool {
        self.playing
    }

    pub fn generation(&self) -> u32 {
        self.generation
    }

    pub fn reset_stream(&mut self) {
        self.clear();
        self.generation = self.generation.wrapping_add(1);
    }

    pub fn push_packet(&mut self, bytes: &[u8]) -> Result<(), PacketError> {
        if bytes.len() % 4 != 0 {
            return Err(PacketError::InvalidLength);
        }
        if bytes.len() / 4 > CAPACITY - self.len {
            return Err(PacketError::BufferFull);
        }
        for sample in bytes.chunks_exact(4) {
            let left = u16::from_le_bytes([sample[0], sample[1]]);
            let right = u16::from_le_bytes([sample[2], sample[3]]);
            self.frames[(self.head + self.len) % CAPACITY] =
                (u32::from(left) << 16) | u32::from(right);
            self.len += 1;
        }
        Ok(())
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

pub fn update_sample_rate(current: &AtomicU32, rate: u32, buffer: &mut Buffer) {
    if current.swap(rate, Ordering::Relaxed) != rate {
        buffer.reset_stream();
    }
}

pub fn nearest_sample_rate(rate: u32) -> Option<u32> {
    match rate {
        0..=46_050 => Some(44_100),
        46_051..=0x7f_ffff => Some(48_000),
        _ => None,
    }
}

pub struct ReceiveStats {
    pub invalid_packets: AtomicU32,
    pub dropped_packets: AtomicU32,
    pub receive_overflows: AtomicU32,
    pub received_frames: AtomicU32,
    pub measurement_generation: AtomicU32,
}

impl ReceiveStats {
    pub const fn new() -> Self {
        Self {
            invalid_packets: AtomicU32::new(0),
            dropped_packets: AtomicU32::new(0),
            receive_overflows: AtomicU32::new(0),
            received_frames: AtomicU32::new(0),
            measurement_generation: AtomicU32::new(0),
        }
    }

    pub fn record_packet(&self, len: usize, result: Result<(), PacketError>) {
        match result {
            Ok(()) => {
                self.received_frames
                    .fetch_add((len / 4) as u32, Ordering::Relaxed);
            }
            Err(PacketError::InvalidLength) => {
                self.invalid_packets.fetch_add(1, Ordering::Relaxed);
                self.measurement_generation.fetch_add(1, Ordering::Relaxed);
            }
            Err(PacketError::BufferFull) => {
                self.received_frames
                    .fetch_add((len / 4) as u32, Ordering::Relaxed);
                self.dropped_packets.fetch_add(1, Ordering::Relaxed);
                self.measurement_generation.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn record_overflow(&self) {
        self.receive_overflows.fetch_add(1, Ordering::Relaxed);
        self.measurement_generation.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn divider(sys_hz: u32, rate: u32) -> u32 {
    ((u64::from(sys_hz) * 256) / (u64::from(rate) * 64)) as u32
}

pub fn scale_frame(frame: u32, gains: [i32; 2]) -> u32 {
    let left = (frame >> 16) as u16 as i16 as i32;
    let right = frame as u16 as i16 as i32;
    let left = ((left * gains[0]) >> 15) as i16 as u16;
    let right = ((right * gains[1]) >> 15) as i16 as u16;
    (u32::from(left) << 16) | u32::from(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_frame(buffer: &mut Buffer, frame: u32) -> Result<(), PacketError> {
        let left = (frame >> 16) as u16;
        let right = frame as u16;
        let [l0, l1] = left.to_le_bytes();
        let [r0, r1] = right.to_le_bytes();
        buffer.push_packet(&[l0, l1, r0, r1])
    }

    #[test]
    fn divider_tracks_both_sample_rates() {
        for rate in [44_100, 48_000] {
            let div = divider(150_000_000, rate);
            let nominal =
                (u64::from(150_000_000u32) * 256 * 16384 / (64 * u64::from(div) * 1000)) as u32;
            let expected = rate * 16384 / 1000;
            assert!(nominal.abs_diff(expected) < 200);
        }
    }

    #[test]
    fn buffer_capacity_and_start_level_are_4096_and_2048_frames() {
        assert_eq!(CAPACITY, 4096);
        assert_eq!(START_LEVEL, 2048);
    }

    #[test]
    fn stereo_pcm_is_scaled_and_ordered_for_i2s() {
        assert_eq!(scale_frame(0x4000_c000, [16384, 16384]), 0x2000_e000);
        assert_eq!(scale_frame(0x4000_c000, [0, 16384]), 0x0000_e000);
        assert_eq!(scale_frame(0x4000_c000, [16384, 0]), 0x2000_0000);
        assert_eq!(scale_frame(0x7fff_8000, [0, 0]), 0);
        for sample in 0..=u16::MAX {
            let frame = (u32::from(sample) << 16) | u32::from(!sample);
            assert_eq!(scale_frame(frame, [32768, 32768]), frame);
        }
    }

    #[test]
    fn buffer_starts_at_threshold_and_recovers_after_underrun() {
        let mut buffer = Buffer::new();
        for i in 0..START_LEVEL - 1 {
            assert_eq!(push_frame(&mut buffer, i as u32 + 1), Ok(()));
        }
        let mut out = [1; 2];
        buffer.fill(&mut out);
        assert_eq!(out, [0, 0]);
        assert_eq!(push_frame(&mut buffer, START_LEVEL as u32), Ok(()));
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
            assert_eq!(push_frame(&mut buffer, i as u32), Ok(()));
        }
        assert_eq!(push_frame(&mut buffer, 1), Err(PacketError::BufferFull));
        let mut out = [0; 48];
        buffer.fill(&mut out);
        for i in 0..48 {
            assert_eq!(push_frame(&mut buffer, i as u32), Ok(()));
        }
        assert_eq!(push_frame(&mut buffer, 1), Err(PacketError::BufferFull));
        assert_eq!(out[47], 47);
    }

    #[test]
    fn invalid_or_oversized_packets_are_dropped_without_partial_frames() {
        let mut buffer = Buffer::new();
        let stats = ReceiveStats::new();
        for i in 0..CAPACITY - 1 {
            assert_eq!(push_frame(&mut buffer, i as u32), Ok(()));
        }
        stats.record_packet(3, buffer.push_packet(&[1, 2, 3]));
        stats.record_packet(8, buffer.push_packet(&[1; 8]));
        stats.record_packet(4, Ok(()));
        assert_eq!(stats.invalid_packets.load(Ordering::Relaxed), 1);
        assert_eq!(stats.dropped_packets.load(Ordering::Relaxed), 1);
        assert_eq!(stats.received_frames.load(Ordering::Relaxed), 3);
        assert_eq!(stats.measurement_generation.load(Ordering::Relaxed), 2);
        stats.record_overflow();
        assert_eq!(stats.receive_overflows.load(Ordering::Relaxed), 1);
        assert_eq!(stats.measurement_generation.load(Ordering::Relaxed), 3);
        assert_eq!(buffer.len(), CAPACITY - 1);
        assert_eq!(buffer.push_packet(&[0x34, 0x12, 0x78, 0x56]), Ok(()));
        assert_eq!(buffer.push_packet(&[]), Ok(()));
        let mut out = [0; CAPACITY];
        buffer.fill(&mut out);
        assert_eq!(out[CAPACITY - 2], (CAPACITY - 2) as u32);
        assert_eq!(out[CAPACITY - 1], 0x1234_5678);
        assert_eq!(buffer.push_packet(&[0; 8]), Ok(()));
    }

    #[test]
    fn queued_audio_uses_gain_at_output_time() {
        let mut buffer = Buffer::new();
        for _ in 0..START_LEVEL {
            assert_eq!(buffer.push_packet(&[0x00, 0x40, 0x00, 0xc0]), Ok(()));
        }
        let mut samples = [0; 1];
        buffer.fill(&mut samples);
        assert_eq!(scale_frame(samples[0], [0, 16384]), 0x0000_e000);
        buffer.fill(&mut samples);
        assert_eq!(scale_frame(samples[0], [32768, 0]), 0x4000_0000);
    }

    #[test]
    fn repeated_rate_preserves_buffer_and_rate_change_clears_it() {
        let rate = AtomicU32::new(48_000);
        let mut buffer = Buffer::new();
        for _ in 0..START_LEVEL {
            assert_eq!(push_frame(&mut buffer, 0x4000_c000), Ok(()));
        }
        let mut out = [0; 1];
        buffer.fill(&mut out);
        update_sample_rate(&rate, 48_000, &mut buffer);
        assert_eq!(buffer.len(), START_LEVEL - 1);
        assert_eq!(buffer.generation(), 0);
        buffer.fill(&mut out);
        assert_eq!(out[0], 0x4000_c000);
        update_sample_rate(&rate, 44_100, &mut buffer);
        assert_eq!(rate.load(Ordering::Relaxed), 44_100);
        assert_eq!(buffer.len(), 0);
        assert_eq!(buffer.generation(), 1);
        buffer.fill(&mut out);
        assert_eq!(out[0], 0);
    }

    #[test]
    fn unsupported_sample_rates_are_rounded_to_the_nearest_supported_rate() {
        assert_eq!(nearest_sample_rate(0), Some(44_100));
        assert_eq!(nearest_sample_rate(44_100), Some(44_100));
        assert_eq!(nearest_sample_rate(46_050), Some(44_100));
        assert_eq!(nearest_sample_rate(46_051), Some(48_000));
        assert_eq!(nearest_sample_rate(48_000), Some(48_000));
        assert_eq!(nearest_sample_rate(0x7f_ffff), Some(48_000));
        assert_eq!(nearest_sample_rate(0x80_0000), None);
    }
}
