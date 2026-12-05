use core::sync::atomic::Ordering;
use embassy_rp::peripherals::USB;
use embassy_rp::usb::{Driver, Endpoint, In, Out};
use embassy_usb::control::{InResponse, OutResponse, Recipient, Request, RequestType};
use embassy_usb::descriptor::{SynchronizationType, UsageType};
use embassy_usb::driver::{
    Endpoint as _, EndpointAddress, EndpointError, EndpointIn, EndpointOut, EndpointType,
};
use embassy_usb::types::InterfaceNumber;
use embassy_usb::{Builder, Handler};

use crate::{ACTIVE, AUDIO, MUTED, SAMPLE_RATE, audio, volume};

const OUT_ADDRESS: u8 = 0x01;
const FEEDBACK_ADDRESS: u8 = 0x82;
const MAX_PACKET: usize = 196;
static VOLUME: volume::Volumes = volume::Volumes::new();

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
    fn reset(&mut self) {
        ACTIVE.store(false, Ordering::Relaxed);
        critical_section::with(|cs| AUDIO.borrow(cs).borrow_mut().clear());
    }

    fn configured(&mut self, configured: bool) {
        if !configured {
            self.reset();
        }
    }

    fn set_alternate_setting(&mut self, iface: InterfaceNumber, alternate: u8) {
        if iface == InterfaceNumber(1) {
            ACTIVE.store(alternate == 1, Ordering::Relaxed);
            critical_section::with(|cs| AUDIO.borrow(cs).borrow_mut().clear());
        }
    }

    fn control_out(&mut self, req: Request, data: &[u8]) -> Option<OutResponse> {
        if !target(&req) {
            return None;
        }
        let channel = req.value as u8;
        let accepted = match (req.recipient, req.request, req.value >> 8, channel, data) {
            (Recipient::Interface, 0x01, 1, 0, [value]) if *value <= 1 => {
                MUTED.store(*value != 0, Ordering::Relaxed);
                true
            }
            (Recipient::Interface, 0x01, 2, channel, [lo, hi]) => {
                VOLUME.set(channel, i16::from_le_bytes([*lo, *hi]))
            }
            (Recipient::Endpoint, 0x01, 1, 0, [lo, mid, hi]) => {
                let rate = u32::from(*lo) | (u32::from(*mid) << 8) | (u32::from(*hi) << 16);
                if rate != 44_100 && rate != 48_000 {
                    false
                } else {
                    SAMPLE_RATE.store(rate, Ordering::Relaxed);
                    critical_section::with(|cs| AUDIO.borrow(cs).borrow_mut().clear());
                    true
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
            (Recipient::Interface, 0x81, 1, 0) => (u32::from(MUTED.load(Ordering::Relaxed)), 1),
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
        alt.descriptor(0x24, &[6, 2, 1, 1, 1, 2, 2, 0]);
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
    loop {
        out.wait_enabled().await;
        loop {
            match out.read(&mut bytes).await {
                Ok(len) if len % 4 == 0 => {
                    let gains = if MUTED.load(Ordering::Relaxed) {
                        [0, 0]
                    } else {
                        VOLUME.gains()
                    };
                    critical_section::with(|cs| {
                        let mut buffer = AUDIO.borrow(cs).borrow_mut();
                        for sample in bytes[..len].chunks_exact(4) {
                            let frame = crate::stream::pcm_frame(
                                [sample[0], sample[1], sample[2], sample[3]],
                                gains,
                            );
                            assert!(buffer.push(frame), "audio buffer overrun");
                        }
                    });
                }
                Ok(_) => panic!("invalid USB audio packet length"),
                Err(EndpointError::Disabled) => break,
                Err(EndpointError::BufferOverflow) => panic!("USB audio packet exceeds buffer"),
            }
        }
    }
}

pub async fn feedback(mut ep: Endpoint<'_, USB, In>) {
    loop {
        ep.wait_enabled().await;
        loop {
            let rate = SAMPLE_RATE.load(Ordering::Relaxed);
            let div = audio::divider(rate);
            let level = critical_section::with(|cs| AUDIO.borrow(cs).borrow().len()) as i32;
            let feedback = crate::stream::feedback(embassy_rp::clocks::clk_sys_freq(), div, level);
            match ep.write(&feedback.to_le_bytes()[..3]).await {
                Ok(()) => {}
                Err(EndpointError::Disabled) => break,
                Err(EndpointError::BufferOverflow) => panic!("invalid feedback packet size"),
            }
        }
    }
}
