// Feedback control adapted from Pico2_UAC12_USBDDC.
// Copyright (c) 2026 Toshimiyu. MIT license; see LICENSE-MIT-feedback.

#[cfg(test)]
#[path = "stream.rs"]
mod test_stream;

const REFRESH_US: u64 = 4_000;
const MAX_SAMPLE_GAP_US: u64 = 20_000;
const WARMUP_US: u32 = 5_000_000;
const HALF_WINDOW_US: u32 = 15_000_000;
const WINDOW_US: u32 = 2 * HALF_WINDOW_US;
const EXPIRY_US: u64 = 3_600_000_000;

pub struct Sample {
    pub now_us: u64,
    pub rate: u32,
    pub sys_hz: u32,
    pub divider: u32,
    pub level: usize,
    pub playing: bool,
    pub generation: u32,
    pub reset_generation: u32,
    pub suspend_generation: u32,
    pub suspended_at_us: u64,
}

pub struct Feedback {
    target: f32,
    last_update_us: Option<u64>,
    last_value: u32,
    streaming: bool,
    generation: u32,
    reset_generation: u32,
    suspend_generation: u32,
    filtered_level: f32,
    integral_hz: f32,
    transient_us: u32,
    offset: OffsetEstimate,
}

impl Feedback {
    pub const fn new(target: usize) -> Self {
        Self {
            target: target as f32,
            last_update_us: None,
            last_value: 0,
            streaming: false,
            generation: 0,
            reset_generation: 0,
            suspend_generation: 0,
            filtered_level: 0.0,
            integral_hz: 0.0,
            transient_us: 0,
            offset: OffsetEstimate::new(),
        }
    }

    pub fn stop(&mut self, now_us: u64) {
        if self.streaming {
            self.offset.stop(now_us);
            self.streaming = false;
        }
        self.last_update_us = None;
    }

    pub fn update(&mut self, sample: Sample) -> u32 {
        if sample.reset_generation != self.reset_generation {
            self.stop(sample.now_us);
            self.offset.invalidate(sample.now_us);
            self.reset_generation = sample.reset_generation;
        }
        if sample.suspend_generation != self.suspend_generation {
            self.stop(sample.suspended_at_us);
            if let Some(stopped) = &mut self.offset.last_stop_us {
                *stopped = (*stopped).min(sample.suspended_at_us);
            }
            self.suspend_generation = sample.suspend_generation;
        }
        if sample.generation != self.generation {
            self.stop(sample.now_us);
            self.generation = sample.generation;
        }
        if !sample.playing && self.streaming {
            self.stop(sample.now_us);
        }

        if self
            .last_update_us
            .is_some_and(|last| sample.now_us.saturating_sub(last) < REFRESH_US)
        {
            return self.last_value;
        }
        let dt_us = self
            .last_update_us
            .map_or(REFRESH_US, |last| sample.now_us.saturating_sub(last));
        self.last_update_us = Some(sample.now_us);
        let dt = dt_us.min(MAX_SAMPLE_GAP_US) as f32 * 0.000_001;
        let rate = sample.rate as f32;
        let actual_rate = sample.sys_hz as f32 * 256.0 / (sample.divider as f32 * 64.0);

        let adjustment = if !sample.playing {
            rate * 0.000_5
        } else {
            if !self.streaming {
                self.streaming = true;
                self.filtered_level = sample.level as f32;
                self.integral_hz = self.offset.start(sample.now_us) * rate * 0.000_001;
                self.transient_us = 1_000_000;
            } else {
                let alpha = dt / (0.064 + dt);
                self.filtered_level += (sample.level as f32 - self.filtered_level) * alpha;
            }

            self.transient_us = self
                .transient_us
                .saturating_sub(dt_us.min(u32::MAX as u64) as u32);
            let gain_scale = 1.0 - 0.75 * self.transient_us as f32 / 1_000_000.0;
            let (kp, ki) = rate_gains(rate);
            let ki = ki * gain_scale;
            let error = self.target - self.filtered_level;
            let proportional = kp * gain_scale * error;
            let boost = ((error - 128.0) / 384.0).clamp(0.0, 1.0);
            let output_limit = rate * (100.0 + 900.0 * boost) * 0.000_001;
            let integral_limit = rate * 100.0 * 0.000_001;
            self.integral_hz = conditional_integral(
                self.integral_hz,
                ki * error * dt,
                proportional,
                output_limit,
                integral_limit,
            );
            let output = proportional + self.integral_hz;
            let saturated = output >= output_limit || output <= -output_limit;
            let adjustment = output.clamp(-output_limit, output_limit);
            self.offset.sample(
                sample.now_us,
                sample.rate,
                self.filtered_level,
                adjustment,
                saturated,
                boost > 0.0,
            );
            adjustment
        };
        self.last_value = ((actual_rate + adjustment) * (16384.0 / 1000.0) + 0.5) as u32;
        self.last_value
    }
}

fn conditional_integral(
    current: f32,
    increment: f32,
    proportional: f32,
    limit: f32,
    bound: f32,
) -> f32 {
    let next = (current + increment).clamp(-bound, bound);
    let output = proportional + next;
    if (output >= limit && increment > 0.0) || (output <= -limit && increment < 0.0) {
        current
    } else {
        next
    }
}

fn rate_gains(rate: f32) -> (f32, f32) {
    let kp = rate * 0.47e-6;
    (kp, kp * kp * 0.25)
}

struct OffsetEstimate {
    saved_ppm: Option<f32>,
    pending_ppm: Option<f32>,
    last_stop_us: Option<u64>,
    last_sample_us: u64,
    warmup_us: u32,
    window_us: u32,
    correction_sum: i64,
    level_sum: [i64; 2],
    saturated_us: u32,
    boosted: bool,
}

impl OffsetEstimate {
    const fn new() -> Self {
        Self {
            saved_ppm: None,
            pending_ppm: None,
            last_stop_us: None,
            last_sample_us: 0,
            warmup_us: WARMUP_US,
            window_us: 0,
            correction_sum: 0,
            level_sum: [0; 2],
            saturated_us: 0,
            boosted: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(now_us: u64, rate: u32, level: usize, playing: bool) -> Sample {
        Sample {
            now_us,
            rate,
            sys_hz: 150_000_000,
            divider: ((150_000_000u64 * 256) / (u64::from(rate) * 64)) as u32,
            level,
            playing,
            generation: 0,
            reset_generation: 0,
            suspend_generation: 0,
            suspended_at_us: 0,
        }
    }

    #[test]
    fn primes_filter_from_first_playing_level_and_respects_refresh_interval() {
        let mut feedback = Feedback::new(2048);
        let initial = feedback.update(sample(0, 48_000, 10, false));
        assert_eq!(feedback.update(sample(3_999, 48_000, 1000, false)), initial);
        feedback.update(sample(4_000, 48_000, 1000, false));
        feedback.update(sample(8_000, 48_000, 2000, true));
        assert_eq!(feedback.filtered_level, 2000.0);
        feedback.update(sample(12_000, 48_000, 2200, true));
        assert!(feedback.filtered_level > 2000.0 && feedback.filtered_level < 2200.0);
        feedback.update(sample(16_000, 48_000, 0, false));
        feedback.update(sample(20_000, 48_000, 1900, true));
        assert_eq!(feedback.filtered_level, 1900.0);
    }

    #[test]
    fn conditional_integral_prevents_windup_but_allows_unwinding() {
        assert_eq!(conditional_integral(0.0, 0.1, 2.0, 1.0, 0.5), 0.0);
        assert_eq!(conditional_integral(0.0, -0.1, -2.0, 1.0, 0.5), 0.0);
        assert_eq!(conditional_integral(0.0, -0.1, 2.0, 1.0, 0.5), -0.1);
        assert_eq!(conditional_integral(0.0, 0.1, -2.0, 1.0, 0.5), 0.1);
        assert_eq!(conditional_integral(0.4, 0.3, 0.0, 1.0, 0.5), 0.5);
    }

    #[test]
    fn rate_proportional_gain_and_correction_limits_apply_at_both_rates() {
        for rate in [44_100, 48_000] {
            let mut feedback = Feedback::new(2048);
            let input = sample(0, rate, 1948, true);
            let nominal = input.sys_hz as f32 * 256.0 / (input.divider as f32 * 64.0);
            let value = feedback.update(input);
            assert!(value as f32 * 1000.0 / 16384.0 > nominal);
            let mut low = Feedback::new(2048);
            let mut high = Feedback::new(2048);
            let lower = low.update(sample(0, rate, 0, true)) as f32 * 1000.0 / 16384.0;
            let higher = high.update(sample(0, rate, 4096, true)) as f32 * 1000.0 / 16384.0;
            assert!(lower > nominal && lower - nominal <= rate as f32 * 0.001 + 0.1);
            assert!(higher < nominal && nominal - higher <= rate as f32 * 0.0001 + 0.1);
        }
        let (kp_44, ki_44) = rate_gains(44_100.0);
        let (kp_48, ki_48) = rate_gains(48_000.0);
        let ratio = 48_000.0 / 44_100.0;
        assert!((kp_48 / kp_44 - ratio).abs() < 0.0001);
        assert!((ki_48 / ki_44 - ratio * ratio).abs() < 0.0001);
    }

    #[test]
    fn estimates_clock_difference_and_reuses_it_across_streams_and_rates() {
        let mut offset = OffsetEstimate::new();
        offset.start(0);
        for tick in 1..=8_750 {
            offset.sample(tick * 4_000, 48_000, 2048.0, -1.44, false, false);
        }
        let saved = offset
            .saved_ppm
            .expect("a stable window should produce an estimate");
        assert!((saved + 30.0).abs() < 0.2);
        let mut feedback = Feedback::new(2048);
        feedback.offset = offset;
        feedback.update(sample(35_004_000, 48_000, 2048, true));
        assert!((feedback.integral_hz - saved * 48_000.0e-6).abs() < 0.001);
        feedback.stop(36_000_000);
        let mut next = sample(36_004_000, 44_100, 2048, true);
        next.generation = 1;
        feedback.update(next);
        assert!((feedback.integral_hz - saved * 44_100.0e-6).abs() < 0.001);
        let mut reset = sample(36_008_000, 44_100, 2048, true);
        reset.generation = 1;
        reset.reset_generation = 1;
        feedback.update(reset);
        assert_eq!(feedback.offset.saved_ppm, None);
        assert_eq!(feedback.integral_hz, 0.0);
    }

    #[test]
    fn unstable_windows_are_rejected_and_saved_estimates_expire() {
        let mut offset = OffsetEstimate::new();
        offset.saved_ppm = Some(20.0);
        offset.start(0);
        for tick in 1..=8_750 {
            offset.sample(tick * 4_000, 48_000, 2048.0, 1.0, false, true);
        }
        assert_eq!(offset.saved_ppm, Some(20.0));
        offset.sample(35_024_001, 48_000, 2048.0, 1.0, false, false);
        assert_eq!(offset.window_us, 0);
        assert_eq!(offset.warmup_us, WARMUP_US);
        offset.stop(36_000_000);
        assert_eq!(offset.start(36_000_000 + EXPIRY_US - 1), 20.0);
        assert_eq!(offset.start(36_000_000 + EXPIRY_US), 0.0);
    }

    #[test]
    fn large_estimate_changes_require_confirmation_and_outliers_are_discarded() {
        let mut offset = OffsetEstimate::new();
        offset.saved_ppm = Some(10.0);
        offset.correction_sum = 400 * i64::from(WINDOW_US);
        offset.finish(48_000);
        assert_eq!(offset.saved_ppm, Some(10.0));
        assert_eq!(offset.pending_ppm, Some(40.0));
        offset.finish(48_000);
        assert!((offset.saved_ppm.unwrap() - 19.0).abs() < 0.001);
        offset.saturated_us = WINDOW_US / 2 + 1;
        offset.correction_sum = 1000 * i64::from(WINDOW_US);
        offset.finish(48_000);
        assert!((offset.saved_ppm.unwrap() - 19.0).abs() < 0.001);
        offset.saturated_us = 0;
        offset.finish(48_000);
        assert_eq!(offset.saved_ppm, None);
    }

    #[test]
    fn suspension_discards_partial_windows_and_expires_old_estimates() {
        let mut feedback = Feedback::new(2048);
        feedback.offset.saved_ppm = Some(20.0);
        feedback.update(sample(0, 48_000, 2048, true));
        feedback.update(sample(4_000, 48_000, 2048, true));
        feedback.stop(12_000);
        let mut resumed = sample(8_000 + EXPIRY_US, 48_000, 2048, true);
        resumed.suspend_generation = 1;
        resumed.suspended_at_us = 8_000;
        feedback.update(resumed);
        assert_eq!(feedback.offset.saved_ppm, None);
        assert_eq!(feedback.integral_hz, 0.0);
        assert_eq!(feedback.offset.warmup_us, WARMUP_US);
    }

    #[test]
    fn closed_loop_reduces_clock_drift_without_exhausting_buffer() {
        for rate in [44_100, 48_000] {
            for drift_ppm in [-30.0, 30.0] {
                let mut feedback = Feedback::new(2048);
                let first = sample(0, rate, 2048, true);
                let actual = f64::from(first.sys_hz) * 256.0 / (f64::from(first.divider) * 64.0);
                let drift = f64::from(rate) * drift_ppm * 1.0e-6;
                let mut level = 2048.0f64;
                for tick in 0..150_000 {
                    let input = sample(tick * 4_000, rate, level.round() as usize, true);
                    let requested = f64::from(feedback.update(input)) * 1000.0 / 16384.0;
                    level += (requested + drift - actual) * 0.004;
                    assert!(level > 0.0 && level < 4096.0);
                }
                assert!(
                    (level - 2048.0).abs() < 5.0,
                    "rate={rate}, drift={drift_ppm}, level={level}"
                );
                assert!(feedback.offset.saved_ppm.is_some());
            }
        }
    }

    #[test]
    fn packet_and_dma_block_simulation_keeps_stream_playing() {
        for rate in [44_100, 48_000] {
            for drift_ppm in [-30.0, 30.0] {
                let mut buffer = test_stream::Buffer::new();
                let mut feedback = Feedback::new(test_stream::START_LEVEL);
                let first = sample(0, rate, 0, false);
                let actual = f64::from(first.sys_hz) * 256.0 / (f64::from(first.divider) * 64.0);
                let mut value = feedback.update(first);
                let mut host_phase = 0.0;
                let mut dma_phase = 0.0;
                let mut started = false;
                let packet = [0; 196];
                let mut output = [0; 48];
                for tick in 1..=180_000 {
                    host_phase += f64::from(value) / 16384.0 + f64::from(rate) * drift_ppm * 1.0e-9;
                    let frames = host_phase as usize;
                    host_phase -= frames as f64;
                    assert!(frames <= 49);
                    assert_eq!(buffer.push_packet(&packet[..frames * 4]), Ok(()));
                    dma_phase += actual / 1000.0;
                    if dma_phase >= 48.0 {
                        dma_phase -= 48.0;
                        if started {
                            assert!(buffer.playing() && buffer.len() >= 48);
                        }
                        buffer.fill(&mut output);
                        started |= buffer.playing();
                    }
                    let input = sample(tick * 1_000, rate, buffer.len(), buffer.playing());
                    value = feedback.update(input);
                }
                assert!(started);
                assert!((buffer.len() as i32 - 2048).abs() < 150);
                assert!(feedback.offset.saved_ppm.is_some());
            }
        }
    }
}

impl OffsetEstimate {
    fn clear_window(&mut self, now_us: u64) {
        self.last_sample_us = now_us;
        self.warmup_us = WARMUP_US;
        self.window_us = 0;
        self.correction_sum = 0;
        self.level_sum = [0; 2];
        self.saturated_us = 0;
        self.boosted = false;
        self.pending_ppm = None;
    }

    fn invalidate(&mut self, now_us: u64) {
        self.saved_ppm = None;
        self.last_stop_us = None;
        self.clear_window(now_us);
    }

    fn start(&mut self, now_us: u64) -> f32 {
        if self
            .last_stop_us
            .is_some_and(|stopped| now_us.saturating_sub(stopped) >= EXPIRY_US)
        {
            self.saved_ppm = None;
        }
        self.clear_window(now_us);
        self.saved_ppm.unwrap_or(0.0)
    }

    fn stop(&mut self, now_us: u64) {
        self.last_stop_us = Some(now_us);
        self.clear_window(now_us);
    }

    fn sample(
        &mut self,
        now_us: u64,
        rate: u32,
        level: f32,
        adjustment: f32,
        saturated: bool,
        boosted: bool,
    ) {
        let elapsed = now_us.saturating_sub(self.last_sample_us);
        self.last_sample_us = now_us;
        if elapsed > MAX_SAMPLE_GAP_US || rate == 0 {
            self.clear_window(now_us);
            return;
        }
        let mut remaining = elapsed as u32;
        let skipped = remaining.min(self.warmup_us);
        self.warmup_us -= skipped;
        remaining -= skipped;
        let level_tenths = (level * 10.0) as i32;
        let correction_tenths = (adjustment * (10_000_000.0 / rate as f32)) as i32;
        while remaining != 0 {
            let half = usize::from(self.window_us >= HALF_WINDOW_US);
            let boundary = (half as u32 + 1) * HALF_WINDOW_US;
            let weight = remaining.min(boundary - self.window_us);
            self.level_sum[half] += i64::from(level_tenths) * i64::from(weight);
            self.correction_sum += i64::from(correction_tenths) * i64::from(weight);
            if saturated {
                self.saturated_us += weight;
            }
            self.boosted |= boosted;
            self.window_us += weight;
            remaining -= weight;
            if self.window_us == WINDOW_US {
                self.finish(rate);
                self.window_us = 0;
                self.correction_sum = 0;
                self.level_sum = [0; 2];
                self.saturated_us = 0;
                self.boosted = false;
            }
        }
    }

    fn finish(&mut self, rate: u32) {
        let first = self.level_sum[0] as f32 / HALF_WINDOW_US as f32 / 10.0;
        let second = self.level_sum[1] as f32 / HALF_WINDOW_US as f32 / 10.0;
        let slope = (second - first) / 15.0;
        let correction = self.correction_sum as f32 / WINDOW_US as f32 / 10.0;
        let estimate = correction - slope * 1_000_000.0 / rate as f32;
        if self.boosted || self.saturated_us > WINDOW_US / 2 {
            self.pending_ppm = None;
        } else if !estimate.is_finite() || estimate.abs() > 80.0 {
            self.saved_ppm = None;
            self.pending_ppm = None;
        } else if let Some(saved) = self.saved_ppm {
            if (estimate - saved).abs() >= 15.0
                && self
                    .pending_ppm
                    .is_none_or(|pending| (estimate - pending).abs() > 5.0)
            {
                self.pending_ppm = Some(estimate);
            } else {
                self.saved_ppm = Some(0.7 * saved + 0.3 * estimate);
                self.pending_ppm = None;
            }
        } else {
            self.saved_ppm = Some(estimate);
            self.pending_ppm = None;
        }
    }
}
