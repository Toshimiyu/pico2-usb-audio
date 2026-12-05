#![no_std]
#![no_main]

mod audio;
mod feedback;
mod mute;
mod stream;
mod usb;
mod volume;

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32};
use critical_section::Mutex;
use embassy_executor::Spawner;
use embassy_futures::join::join4;
use embassy_rp::bind_interrupts;
use embassy_rp::peripherals::{PIO0, USB};
use embassy_rp::pio::InterruptHandler;
use embassy_rp::usb::InterruptHandler as UsbInterruptHandler;
use embassy_time::Instant;
use panic_halt as _;

bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => UsbInterruptHandler<USB>;
    PIO0_IRQ_0 => InterruptHandler<PIO0>;
});

static SAMPLE_RATE: AtomicU32 = AtomicU32::new(44_100);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static AUDIO: Mutex<RefCell<stream::Buffer>> = Mutex::new(RefCell::new(stream::Buffer::new()));

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_rp::init(Default::default());
    let started_at = Instant::now();
    let driver = embassy_rp::usb::Driver::new(p.USB, Irqs);
    let mut handler = usb::AudioControl;
    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 16];
    let mut msos_descriptor = [0; 16];
    let mut control_buf = [0; 64];
    let mut config = embassy_usb::Config::new(0x2e8a, 0xfedd);
    config.device_class = 0;
    config.device_sub_class = 0;
    config.device_protocol = 0;
    config.device_release = 0x0200;
    config.bcd_usb = embassy_usb::UsbVersion::Two;
    config.full_speed_only = true;
    config.composite_with_iads = false;
    config.manufacturer = Some("Toshimiyu");
    config.product = Some("pico2-usb-audio");
    config.serial_number = Some("202612051517");
    let mut builder = embassy_usb::Builder::new(
        driver,
        config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut msos_descriptor,
        &mut control_buf,
    );
    builder.handler(&mut handler);
    let (out, feedback) = usb::add_audio(&mut builder);
    let mut device = builder.build();
    join4(
        device.run(),
        usb::receive(out),
        usb::feedback(feedback),
        audio::output(p.PIO0, p.DMA_CH0, p.PIN_9, p.PIN_10, p.PIN_11, started_at),
    )
    .await;
}
