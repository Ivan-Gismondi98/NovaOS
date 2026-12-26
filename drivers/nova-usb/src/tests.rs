extern crate std;

use std::vec::Vec;

use crate::{
    Configuration, Device, Endpoint, HID_CLASS, Request, Transfer, control_size, descriptor,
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
    assert_eq!(Device::read(&DEVICE[..17]), None);
    for (index, value) in [(0, 17), (1, 2)] {
        let mut data = DEVICE;
        data[index] = value;
        assert_eq!(Device::read(&data), None);
    }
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
