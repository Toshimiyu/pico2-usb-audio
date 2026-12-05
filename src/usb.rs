use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use critical_section::Mutex;
use embassy_futures::select::{Either, select};
use embassy_rp::peripherals::USB;
use embassy_rp::usb::{Driver, Endpoint, In, Out};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::Instant;
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embassy_usb::descriptor::{SynchronizationType, UsageType};
use embassy_usb::driver::{
    Endpoint as _, EndpointAddress, EndpointError, EndpointIn, EndpointOut, EndpointType,
};
use embassy_usb::types::InterfaceNumber;
use embassy_usb::{Builder, Handler};

use crate::{ACTIVE, AUDIO, SAMPLE_RATE, audio, feedback, mute, stream, volume};

const OUT_ADDRESS: u8 = 0x01;
const FEEDBACK_ADDRESS: u8 = 0x82;
const MAX_PACKET: usize = 196;
static VOLUME: volume::Volumes = volume::Volumes::new();
static MUTES: mute::Mutes = mute::Mutes::new();
static RESET_GENERATION: AtomicU32 = AtomicU32::new(0);
static SUSPEND_EVENT: Mutex<RefCell<(u32, u64)>> = Mutex::new(RefCell::new((0, 0)));
static SUSPENDED: AtomicBool = AtomicBool::new(false);
static RECEIVE_STATS: stream::ReceiveStats = stream::ReceiveStats::new();
static RECEIVE_RECONFIGURED: Signal<CriticalSectionRawMutex, ()> = Signal::new();
static FEEDBACK_RECONFIGURED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

pub fn gains() -> [i32; 2] {
    MUTES.apply(VOLUME.gains())
}

pub struct AudioControl;

fn target(req: &Request) -> bool {
    req.request_type == RequestType::Class
        && match req.recipient {
            Recipient::Interface => req.index == 0x0200,
            Recipient::Endpoint => req.index == OUT_ADDRESS as u16 && (req.value & 0xff) == 0,
            _ => false,
        }
}

impl Handler for AudioControl {
    fn enabled(&mut self, enabled: bool) {
        if !enabled {
            self.reset();
        }
    }

    fn reset(&mut self) {
        critical_section::with(|cs| {
            ACTIVE.store(false, Ordering::Relaxed);
            SUSPENDED.store(false, Ordering::Relaxed);
            AUDIO.borrow(cs).borrow_mut().reset_stream();
            RESET_GENERATION.fetch_add(1, Ordering::Relaxed);
        });
        RECEIVE_RECONFIGURED.signal(());
        FEEDBACK_RECONFIGURED.signal(());
    }

    fn suspended(&mut self, suspended: bool) {
        if suspended {
            let now = Instant::now().as_micros();
            critical_section::with(|cs| {
                let mut event = SUSPEND_EVENT.borrow(cs).borrow_mut();
                *event = (event.0.wrapping_add(1), now);
            });
        }
        SUSPENDED.store(suspended, Ordering::Relaxed);
        FEEDBACK_RECONFIGURED.signal(());
    }

    fn configured(&mut self, configured: bool) {
        if !configured {
            self.reset();
        } else {
            RECEIVE_RECONFIGURED.signal(());
        }
    }

    fn set_alternate_setting(&mut self, iface: InterfaceNumber, alternate: u8) {
        if iface == InterfaceNumber(1) {
            critical_section::with(|cs| {
                ACTIVE.store(alternate == 1, Ordering::Relaxed);
                AUDIO.borrow(cs).borrow_mut().reset_stream();
            });
            RECEIVE_RECONFIGURED.signal(());
            FEEDBACK_RECONFIGURED.signal(());
        }
    }

    fn control_out(&mut self, req: Request, data: &[u8]) -> Option<OutResponse> {
        if !target(&req) {
            return None;
        }
        let channel = req.value as u8;
        let accepted = match (req.recipient, req.request, req.value >> 8, channel, data) {
            (Recipient::Interface, 0x01, 1, channel, [value]) if *value <= 1 => {
                MUTES.set(channel, *value != 0)
            }
            (Recipient::Interface, 0x01, 2, channel, [lo, hi]) => {
                VOLUME.set(channel, i16::from_le_bytes([*lo, *hi]))
            }
            (Recipient::Endpoint, 0x01, 1, 0, [lo, mid, hi]) => {
                let rate = u32::from(*lo) | (u32::from(*mid) << 8) | (u32::from(*hi) << 16);
                if let Some(rate) = stream::nearest_sample_rate(rate) {
                    let changed = critical_section::with(|cs| {
                        let changed = SAMPLE_RATE.load(Ordering::Relaxed) != rate;
                        stream::update_sample_rate(
                            &SAMPLE_RATE,
                            rate,
                            &mut AUDIO.borrow(cs).borrow_mut(),
                        );
                        changed
                    });
                    if changed {
                        FEEDBACK_RECONFIGURED.signal(());
                    }
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        Some(if accepted {
            OutResponse::Accepted
        } else {
            OutResponse::Rejected
        })
    }

    fn control_in<'a>(&'a mut self, req: Request, buf: &'a mut [u8]) -> Option<InResponse<'a>> {
        if !target(&req) {
            return None;
        }
        let channel = req.value as u8;
        let (value, len) = match (req.recipient, req.request, req.value >> 8, channel) {
            (Recipient::Interface, 0x81, 1, channel) => {
                let Some(muted) = MUTES.get(channel) else {
                    return Some(InResponse::Rejected);
                };
                (u32::from(muted), 1)
            }
            (Recipient::Interface, 0x81, 2, channel) => {
                let Some(value) = VOLUME.get(channel) else {
                    return Some(InResponse::Rejected);
                };
                (value as u16 as u32, 2)
            }
            (Recipient::Interface, 0x82, 2, 1..=2) => (volume::MIN as u16 as u32, 2),
            (Recipient::Interface, 0x83, 2, 1..=2) => (0, 2),
            (Recipient::Interface, 0x84, 2, 1..=2) => (256, 2),
            (Recipient::Endpoint, 0x81, 1, 0) => (SAMPLE_RATE.load(Ordering::Relaxed), 3),
            _ => return Some(InResponse::Rejected),
        };
        if buf.len() < len {
            return Some(InResponse::Rejected);
        }
        buf[..len].copy_from_slice(&value.to_le_bytes()[..len]);
        Some(InResponse::Accepted(&buf[..len]))
    }
}

pub fn add_audio<'d>(
    builder: &mut Builder<'d, Driver<'d, USB>>,
) -> (Endpoint<'d, USB, Out>, Endpoint<'d, USB, In>) {
    let mut function = builder.function(1, 0, 0);
    {
        let mut interface = function.interface();
        let mut alt = interface.alt_setting(1, 1, 0, None);
        alt.descriptor(0x24, &[1, 0x00, 0x01, 40, 0, 1, 1]);
        alt.descriptor(0x24, &[2, 1, 0x01, 0x01, 0, 2, 3, 0, 0, 0]);
        alt.descriptor(0x24, &[6, 2, 1, 1, 1, 3, 3, 0]);
        alt.descriptor(0x24, &[3, 3, 0x01, 0x03, 0, 2, 0]);
    }
    let mut interface = function.interface();
    interface.alt_setting(1, 2, 0, None);
    let mut alt = interface.alt_setting(1, 2, 0, None);
    alt.descriptor(0x24, &[1, 1, 1, 1, 0]);
    alt.descriptor(0x24, &[2, 1, 2, 2, 16, 2, 0x44, 0xac, 0, 0x80, 0xbb, 0]);
    let out = alt.alloc_endpoint_out(
        EndpointType::Isochronous,
        Some(EndpointAddress::from(OUT_ADDRESS)),
        MAX_PACKET as u16,
        1,
    );
    let feedback = alt.alloc_endpoint_in(
        EndpointType::Isochronous,
        Some(EndpointAddress::from(FEEDBACK_ADDRESS)),
        3,
        1,
    );
    alt.endpoint_descriptor(
        out.info(),
        SynchronizationType::Asynchronous,
        UsageType::DataEndpoint,
        &[0, FEEDBACK_ADDRESS],
    );
    alt.descriptor(0x25, &[1, 1, 0, 0, 0]);
    alt.endpoint_descriptor(
        feedback.info(),
        SynchronizationType::NoSynchronization,
        UsageType::FeedbackEndpoint,
        &[2, 0],
    );
    (out, feedback)
}

pub async fn receive(mut out: Endpoint<'_, USB, Out>) {
    let mut bytes = [0; MAX_PACKET];
    let mut overflow_pending = false;
    loop {
        out.wait_enabled().await;
        loop {
            match out.read(&mut bytes).await {
                Ok(len) => {
                    overflow_pending = false;
                    critical_section::with(|cs| {
                        let result = AUDIO.borrow(cs).borrow_mut().push_packet(&bytes[..len]);
                        RECEIVE_STATS.record_packet(len, result);
                    });
                }
                Err(EndpointError::Disabled) => {
                    overflow_pending = false;
                    break;
                }
                Err(EndpointError::BufferOverflow) => {
                    if !overflow_pending {
                        critical_section::with(|_| RECEIVE_STATS.record_overflow());
                        overflow_pending = true;
                    }
                    // The RP driver rearms the endpoint on USB reconfiguration, not on overflow.
                    RECEIVE_RECONFIGURED.wait().await;
                    out.wait_enabled().await;
                }
            }
        }
    }
}

pub async fn feedback(mut ep: Endpoint<'_, USB, In>) {
    let mut controller = feedback::Feedback::new(stream::START_LEVEL);
    loop {
        ep.wait_enabled().await;
        loop {
            if !ACTIVE.load(Ordering::Relaxed) {
                controller.stop(Instant::now().as_micros());
                FEEDBACK_RECONFIGURED.wait().await;
                break;
            }
            if SUSPENDED.load(Ordering::Relaxed) {
                controller.stop(Instant::now().as_micros());
                FEEDBACK_RECONFIGURED.wait().await;
                continue;
            }
            let (
                now_us,
                rate,
                level,
                playing,
                generation,
                reset_generation,
                suspend,
                frames,
                faults,
            ) = critical_section::with(|cs| {
                let buffer = AUDIO.borrow(cs).borrow();
                (
                    Instant::now().as_micros(),
                    SAMPLE_RATE.load(Ordering::Relaxed),
                    buffer.len(),
                    ACTIVE.load(Ordering::Relaxed) && buffer.playing(),
                    buffer.generation(),
                    RESET_GENERATION.load(Ordering::Relaxed),
                    *SUSPEND_EVENT.borrow(cs).borrow(),
                    RECEIVE_STATS.received_frames.load(Ordering::Relaxed),
                    RECEIVE_STATS.measurement_generation.load(Ordering::Relaxed),
                )
            });
            let sample = feedback::Sample {
                now_us,
                rate,
                sys_hz: embassy_rp::clocks::clk_sys_freq(),
                divider: audio::divider(rate),
                level,
                playing,
                generation,
                reset_generation,
                suspend_generation: suspend.0,
                suspended_at_us: suspend.1,
                received_frames: frames,
                receive_generation: faults,
            };
            let value = controller.update(sample);
            let bytes = value.to_le_bytes();
            // The RP driver's pending IN write does not report endpoint disable.
            match select(ep.write(&bytes[..3]), FEEDBACK_RECONFIGURED.wait()).await {
                Either::First(Ok(())) | Either::Second(()) => {}
                Either::First(Err(EndpointError::Disabled)) => {
                    controller.stop(Instant::now().as_micros());
                    break;
                }
                Either::First(Err(EndpointError::BufferOverflow)) => {
                    panic!("invalid feedback packet size")
                }
            }
        }
    }
}
