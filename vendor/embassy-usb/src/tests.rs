use core::future::Future;
use core::task::{Context, Waker};

use crate::control::Request;
use crate::driver::{
    Bus, ControlPipe, Driver, Endpoint, EndpointAddress, EndpointAllocError, EndpointError,
    EndpointIn, EndpointInfo, EndpointOut, EndpointType, Event, Unsupported,
};
use crate::{Builder, Config, UsbVersion};

struct TestDriver;
struct TestBus;
struct TestControlPipe {
    rejected: bool,
    data: [u8; 64],
    len: usize,
}
struct TestEndpoint;

impl<'a> Driver<'a> for TestDriver {
    type EndpointOut = TestEndpoint;
    type EndpointIn = TestEndpoint;
    type ControlPipe = TestControlPipe;
    type Bus = TestBus;

    fn alloc_endpoint_out(
        &mut self,
        _: EndpointType,
        _: Option<EndpointAddress>,
        _: u16,
        _: u8,
    ) -> Result<Self::EndpointOut, EndpointAllocError> {
        Err(EndpointAllocError)
    }

    fn alloc_endpoint_in(
        &mut self,
        _: EndpointType,
        _: Option<EndpointAddress>,
        _: u16,
        _: u8,
    ) -> Result<Self::EndpointIn, EndpointAllocError> {
        Err(EndpointAllocError)
    }

    fn start(self, _: u16) -> (Self::Bus, Self::ControlPipe) {
        (
            TestBus,
            TestControlPipe {
                rejected: false,
                data: [0; 64],
                len: 0,
            },
        )
    }
}

impl Bus for TestBus {
    async fn enable(&mut self) {}
    async fn disable(&mut self) {}
    async fn poll(&mut self) -> Event {
        unreachable!()
    }
    fn endpoint_set_enabled(&mut self, _: EndpointAddress, _: bool) {}
    fn endpoint_set_stalled(&mut self, _: EndpointAddress, _: bool) {}
    fn endpoint_is_stalled(&mut self, _: EndpointAddress) -> bool {
        false
    }
    async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
        Err(Unsupported)
    }
}

impl ControlPipe for TestControlPipe {
    fn max_packet_size(&self) -> usize {
        64
    }
    async fn setup(&mut self) -> [u8; 8] {
        unreachable!()
    }
    async fn data_out(&mut self, _: &mut [u8], _: bool, _: bool) -> Result<usize, EndpointError> {
        unreachable!()
    }
    async fn data_in(&mut self, data: &[u8], _: bool, _: bool) -> Result<(), EndpointError> {
        self.data[..data.len()].copy_from_slice(data);
        self.len = data.len();
        Ok(())
    }
    async fn accept(&mut self) {
        unreachable!()
    }
    async fn reject(&mut self) {
        self.rejected = true;
    }
    async fn accept_set_address(&mut self, _: u8) {
        unreachable!()
    }
}

impl Endpoint for TestEndpoint {
    fn info(&self) -> &EndpointInfo {
        unreachable!()
    }
    async fn wait_enabled(&mut self) {
        unreachable!()
    }
}

impl EndpointIn for TestEndpoint {
    async fn write(&mut self, _: &[u8]) -> Result<(), EndpointError> {
        unreachable!()
    }
}

impl EndpointOut for TestEndpoint {
    async fn read(&mut self, _: &mut [u8]) -> Result<usize, EndpointError> {
        unreachable!()
    }
}

fn run(future: impl Future<Output = ()>) {
    let mut future = core::pin::pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    assert!(future.as_mut().poll(&mut context).is_ready());
}

#[test]
fn qualifier_requests_are_rejected_only_for_full_speed_only_devices() {
    for full_speed_only in [false, true] {
        let mut config = Config::new(0x1234, 0x5678);
        config.bcd_usb = UsbVersion::Two;
        config.full_speed_only = full_speed_only;
        let mut config_buf = [0; 64];
        let mut bos_buf = [0; 64];
        let mut msos_buf = [0; 64];
        let mut control_buf = [0; 64];
        let mut device = Builder::new(
            TestDriver,
            config,
            &mut config_buf,
            &mut bos_buf,
            &mut msos_buf,
            &mut control_buf,
        )
        .build();
        let qualifier = Request::parse(&[0x80, 6, 0, 6, 0, 0, 10, 0]);
        run(device.handle_control_in(qualifier));
        if full_speed_only {
            assert!(device.control.rejected);
            assert_eq!(device.control.len, 0);
        } else {
            assert!(!device.control.rejected);
            assert_eq!(device.control.len, 10);
            assert_eq!(device.control.data[1], 6);
        }

        device.control.rejected = false;
        device.control.len = 0;
        let descriptor = Request::parse(&[0x80, 6, 0, 1, 0, 0, 18, 0]);
        run(device.handle_control_in(descriptor));
        assert!(!device.control.rejected);
        assert_eq!(device.control.len, 18);
        assert_eq!(device.control.data[1], 1);
    }
}
