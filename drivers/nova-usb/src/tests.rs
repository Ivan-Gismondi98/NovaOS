extern crate std;

use std::string::String;
use std::vec::Vec;

use crate::{
    Configuration, Device, Endpoint, HID_CLASS, Hub, PortStatus, Request, Transfer, control_size,
    descriptor, first_language, read_text,
};

const DEVICE: [u8; 18] = [
    18, 1, 0x00, 0x02, 0, 0, 0, 64, 0x27, 0x06, 0x01, 0x00, 0, 0, 1, 4, 11, 1,
];
/// Tastiera e mouse in un solo dispositivo; la seconda interfaccia ha anche una variante alternativa.
const CONFIGURATION: [u8; 75] = [
    9, 2, 75, 0, 2, 7, 0, 0xa0, 50, //
    9, 4, 0, 0, 1, 3, 1, 1, 0, //
    9, 0x21, 0x11, 1, 0, 1, 0x22, 63, 0, //
    7, 5, 0x81, 3, 8, 0, 10, //
    9, 4, 1, 0, 1, 3, 1, 2, 0, //
    9, 0x21, 0x11, 1, 0, 1, 0x22, 52, 0, //
    7, 5, 0x82, 3, 0x40, 0x08, 4, //
    9, 4, 1, 1, 0, 3, 0, 0, 0, //
    7, 5, 0x83, 3, 8, 0, 10,
];

#[test]
fn a_device_is_identified() {
    let device = Device::read(&DEVICE).unwrap();
    assert_eq!((device.vendor, device.product), (0x0627, 0x0001));
    assert_eq!(device.name, DEVICE[15]);
    assert_eq!(Device::read(&DEVICE[..17]), None);
    for (index, value) in [(0, 17), (1, 2)] {
        let mut data = DEVICE;
        data[index] = value;
        assert_eq!(Device::read(&data), None);
    }
}

#[test]
fn texts_are_read() {
    let languages = [4, 3, 9, 4];
    assert_eq!(first_language(&languages), Some(0x0409));
    let read = |data: &[u8]| read_text(data).collect::<String>();
    assert_eq!(read(&[8, 3, b'C', 0, 0xe0, 0, 0x3d, 0xd8, 9]), "Cà\u{fffd}");
    // I byte dopo la fine dichiarata non contano, e uno solo non è un carattere.
    assert_eq!(read(&[5, 3, b'A', 0, b'B', 0]), "A");
    for wrong in [
        &[][..],
        &[0],
        &[1, 3],
        &[2, 3],
        &[4, 2, 9, 4],
        &[6, 3, 9, 4],
    ] {
        assert_eq!(first_language(wrong), None);
        assert_eq!(read(wrong), "");
    }
    let request = Request::read_text(2, 0x0409);
    assert_eq!((request.value, request.index), (0x0302, 0x0409));
}

#[test]
fn the_control_packet_has_few_valid_sizes() {
    let size = |version, value| {
        let mut data = DEVICE;
        (data[3], data[7]) = (version, value);
        control_size(&data[..8])
    };
    for value in 0..=u8::MAX {
        let is_valid = [8, 16, 32, 64].contains(&value);
        assert_eq!(size(2, value), is_valid.then_some(value.into()));
    }
    assert_eq!(size(3, 9), Some(512));
    assert_eq!(control_size(&DEVICE[..7]), None);
}

#[test]
fn interfaces_are_found_in_order() {
    assert_eq!(Configuration::total_length(&CONFIGURATION[..9]), Some(75));
    let configuration = Configuration::read(&CONFIGURATION).unwrap();
    assert_eq!(configuration.number, 7);
    let interfaces: Vec<_> = configuration.interfaces().collect();
    let [keyboard, mouse] = interfaces[..] else {
        panic!("{interfaces:?}");
    };
    assert_eq!((keyboard.number, mouse.number), (0, 1));
    assert_eq!(keyboard.class, [HID_CLASS, 1, 1]);
    assert_eq!(keyboard.report_length, Some(63));
    assert_eq!(mouse.report_length, Some(52));
    let endpoint = Endpoint {
        number: 1,
        is_input: true,
        transfer: Transfer::Interrupt,
        packet: 8,
        burst: 0,
        interval: 10,
    };
    assert_eq!(keyboard.endpoints[0], Some(endpoint));
    let endpoint = Endpoint {
        number: 2,
        packet: 64,
        burst: 1,
        interval: 4,
        ..endpoint
    };
    assert_eq!(mouse.endpoints[0], Some(endpoint));
    assert_eq!(mouse.endpoints[1], None);
}

#[test]
fn a_companion_completes_its_endpoint() {
    let mut data = CONFIGURATION[..34].to_vec();
    data.extend_from_slice(&[6, 0x30, 15, 0, 0, 0]);
    data[2] = data.len() as u8;
    let configuration = Configuration::read(&data).unwrap();
    let interface = configuration.interfaces().next().unwrap();
    assert_eq!(interface.endpoints[0].unwrap().burst, 15);
}

#[test]
fn a_broken_chain_is_refused() {
    for length in 0..CONFIGURATION.len() {
        assert!(Configuration::read(&CONFIGURATION[..length]).is_none());
    }
    // Lunghezze che impedirebbero di proseguire o porterebbero fuori.
    for length in [0, 1, 200] {
        let mut data = CONFIGURATION;
        data[9] = length;
        assert!(Configuration::read(&data).is_none());
    }
}

/// Nessun byte, da solo, può provocare un panic o un ciclo senza fine.
#[test]
fn altered_configurations_are_harmless() {
    for index in 0..CONFIGURATION.len() {
        for value in 0..=u8::MAX {
            let mut data = CONFIGURATION;
            data[index] = value;
            if let Some(configuration) = Configuration::read(&data) {
                assert!(configuration.interfaces().count() <= CONFIGURATION.len() / 2);
            }
        }
    }
}

#[test]
fn requests_have_the_expected_bytes() {
    let request = Request::read_descriptor(descriptor::DEVICE, 18);
    assert!(request.is_read());
    assert_eq!(request.encode().to_le_bytes(), [0x80, 6, 0, 1, 0, 0, 18, 0]);
    let request = Request::read_report_descriptor(2, 0x134);
    assert_eq!(
        request.encode().to_le_bytes(),
        [0x81, 6, 0, 0x22, 2, 0, 0x34, 1]
    );
    let endpoint = |is_input| Endpoint {
        number: 3,
        is_input,
        transfer: Transfer::Bulk,
        packet: 512,
        burst: 0,
        interval: 0,
    };
    for (is_input, index) in [(true, 0x83), (false, 3)] {
        assert_eq!(
            Request::clear_stall(&endpoint(is_input))
                .encode()
                .to_le_bytes(),
            [2, 1, 0, 0, index, 0, 0, 0]
        );
    }
    let request = Request::set_configuration(7);
    assert!(!request.is_read());
    assert_eq!(request.length(), 0);
    assert_eq!(request.encode().to_le_bytes(), [0, 9, 7, 0, 0, 0, 0, 0]);
}

#[test]
fn a_hub_is_described() {
    let mut data = [9, 0x29, 8, 0x40, 0, 50, 0, 0, 0xff];
    let hub = Hub {
        ports: 8,
        power_delay: 100,
        think_time: 2,
    };
    assert_eq!(Hub::read(&data, false), Some(hub));
    assert_eq!(Hub::read(&data[..7], false), Some(hub));
    assert_eq!(Hub::read(&data[..6], false), None);
    assert_eq!(Hub::read(&data, true), None);
    for (index, value) in [(0, 6), (1, 0x2a), (2, 0)] {
        let known = core::mem::replace(&mut data[index], value);
        assert_eq!(Hub::read(&data, false), None);
        data[index] = known;
    }
    let data = [12, 0x2a, 4, 0x60, 0, 10, 0, 0, 0, 0, 0, 0];
    let hub = Hub {
        ports: 4,
        power_delay: 20,
        think_time: 0,
    };
    assert_eq!(Hub::read(&data, true), Some(hub));
    assert_eq!(Hub::read(&data[..11], true), None);
}

#[test]
fn hub_requests_reach_the_right_port() {
    let bytes = |request: Request| request.encode().to_le_bytes();
    let read = Hub::read_descriptor(false);
    assert_eq!(bytes(read), [0xa0, 6, 0, 0x29, 0, 0, 7, 0]);
    let read = Hub::read_descriptor(true);
    assert_eq!(bytes(read), [0xa0, 6, 0, 0x2a, 0, 0, 12, 0]);
    assert_eq!(bytes(Hub::set_depth(2)), [0x20, 12, 2, 0, 0, 0, 0, 0]);
    assert_eq!(bytes(Hub::read_port(3)), [0xa3, 0, 0, 0, 3, 0, 4, 0]);
    assert_eq!(bytes(Hub::read_state()), [0xa0, 0, 0, 0, 0, 0, 4, 0]);
    assert_eq!(bytes(Hub::power_port(3)), [0x23, 3, 8, 0, 3, 0, 0, 0]);
    assert_eq!(bytes(Hub::reset_port(3)), [0x23, 3, 4, 0, 3, 0, 0, 0]);
    let request = Hub::acknowledge_reset(3);
    assert_eq!(bytes(request), [0x23, 1, 20, 0, 3, 0, 0, 0]);
    let request = Hub::acknowledge(None, 1);
    assert_eq!(bytes(request), [0x20, 1, 1, 0, 0, 0, 0, 0]);
}

#[test]
fn every_known_change_of_a_port_is_acknowledged() {
    let read = |state: u16, changes: u16, is_version_3| {
        let [a, b] = state.to_le_bytes();
        let [c, d] = changes.to_le_bytes();
        PortStatus::read(&[a, b, c, d], is_version_3).unwrap()
    };
    let changes = |status: PortStatus| status.changes().collect::<Vec<_>>();
    assert_eq!(changes(read(0, 0xffff, false)), [16, 17, 18, 19, 20, 23]);
    assert_eq!(changes(read(0, 0xffff, true)), [16, 19, 20, 25, 26, 29]);
    assert_eq!(changes(read(0xffff, 0, false)), []);

    let status = read(0x203, 0x11, false);
    assert!(status.is_connected() && status.is_enabled() && status.has_changed());
    assert!(status.is_reset() && status.is_low_speed() && !status.is_high_speed());
    assert!(!read(0x10, 0x10, false).is_reset());
    assert_eq!(PortStatus::read(&[0; 3], false), None);
    let changes: Vec<_> = Hub::changes(&[0, 0, 0xff, 0xff]).unwrap().collect();
    assert_eq!(changes, [0, 1]);
}
