// Volume table adapted from usb_audio.c, Copyright (c) 2020 Raspberry Pi (Trading) Ltd.
// SPDX-License-Identifier: BSD-3-Clause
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

use crate::{ACTIVE, AUDIO, MUTED, SAMPLE_RATE, VOLUME, audio};

const OUT_ADDRESS: u8 = 0x01;
const FEEDBACK_ADDRESS: u8 = 0x82;
const MAX_PACKET: usize = 196;
const VOLUME_MIN: i16 = -90 * 256;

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

pub struct AudioControl;

fn target(req: &Request) -> bool {
    req.request_type == RequestType::Class
        && match req.recipient {
            Recipient::Interface => req.index == 0x0200 && (req.value & 0xff) == 0,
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
        let accepted = match (req.recipient, req.request, req.value >> 8, data) {
            (Recipient::Interface, 0x01, 1, [value]) if *value <= 1 => {
                MUTED.store(*value != 0, Ordering::Relaxed);
                true
            }
            (Recipient::Interface, 0x01, 2, [lo, hi]) => {
                let volume = i16::from_le_bytes([*lo, *hi]);
                if !(VOLUME_MIN..=0).contains(&volume) {
                    false
                } else {
                    VOLUME.store(volume, Ordering::Relaxed);
                    true
                }
            }
            (Recipient::Endpoint, 0x01, 1, [lo, mid, hi]) => {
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
        let (value, len) = match (req.recipient, req.request, req.value >> 8) {
            (Recipient::Interface, 0x81, 1) => (u32::from(MUTED.load(Ordering::Relaxed)), 1),
            (Recipient::Interface, 0x81, 2) => (VOLUME.load(Ordering::Relaxed) as u16 as u32, 2),
            (Recipient::Interface, 0x82, 2) => (VOLUME_MIN as u16 as u32, 2),
            (Recipient::Interface, 0x83, 2) => (0, 2),
            (Recipient::Interface, 0x84, 2) => (256, 2),
            (Recipient::Endpoint, 0x81, 1) => (SAMPLE_RATE.load(Ordering::Relaxed), 3),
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
        alt.descriptor(0x24, &[6, 2, 1, 1, 3, 0, 0, 0]);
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
                    let gain = if MUTED.load(Ordering::Relaxed) {
                        0
                    } else {
                        let volume = VOLUME.load(Ordering::Relaxed).clamp(VOLUME_MIN, 0);
                        GAIN[((i32::from(volume) - i32::from(VOLUME_MIN)) / 256) as usize] as i32
                    };
                    critical_section::with(|cs| {
                        let mut buffer = AUDIO.borrow(cs).borrow_mut();
                        for sample in bytes[..len].chunks_exact(4) {
                            let frame = crate::stream::pcm_frame(
                                [sample[0], sample[1], sample[2], sample[3]],
                                gain,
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
