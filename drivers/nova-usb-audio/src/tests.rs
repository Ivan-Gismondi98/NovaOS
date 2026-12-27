extern crate std;

use std::vec;
use std::vec::Vec;

use nova_sound::{PERIOD, PERIOD_LENGTH, Period, decode, encode};
use nova_usb::Configuration;

use super::*;

/// Descrizioni del dispositivo di QEMU, che sa solo riprodurre.
const SPEAKERS: &[&[u8]] = &[
    &[9, 4, 0, 0, 0, 1, 1, 0, 4],
    &[9, 0x24, 1, 0, 1, 43, 0, 1, 1],
    &[12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 5],
    &[13, 0x24, 6, 2, 1, 2, 1, 0, 2, 0, 2, 0, 6],
    &[9, 0x24, 3, 3, 1, 3, 0, 2, 7],
    &[9, 4, 1, 0, 0, 1, 2, 0, 8],
    &[9, 4, 1, 1, 1, 1, 2, 0, 9],
    &[7, 0x24, 1, 1, 0, 1, 0],
    &[11, 0x24, 2, 1, 2, 2, 16, 1, 0x80, 0xbb, 0],
    &[9, 5, 1, 0x0d, 192, 0, 1, 0, 0],
    &[7, 0x25, 1, 0, 0, 0, 0],
];

/// Cuffie con microfono: mixer in uscita, selettore in ingresso, orologio proprio e più varianti.
const HEADSET: &[&[u8]] = &[
    &[9, 4, 2, 0, 0, 1, 1, 0, 0],
    &[10, 0x24, 1, 0, 1, 100, 0, 2, 3, 4],
    &[12, 0x24, 2, 1, 1, 1, 0, 2, 3, 0, 0, 0],
    &[12, 0x24, 2, 2, 1, 2, 0, 1, 0, 0, 0, 0],
    &[12, 0x24, 2, 9, 3, 6, 0, 2, 3, 0, 0, 0],
    // Il microfono si sente anche nelle cuffie.
    &[13, 0x24, 4, 5, 2, 2, 1, 2, 3, 0, 0, 0, 0],
    &[10, 0x24, 6, 6, 5, 1, 1, 2, 2, 0],
    &[9, 0x24, 3, 7, 2, 4, 0, 6, 0],
    &[8, 0x24, 5, 8, 2, 9, 2, 0],
    &[9, 0x24, 6, 10, 8, 1, 3, 0, 0],
    &[9, 0x24, 3, 11, 1, 1, 0, 10, 0],
    // Uscita: 24 bit, 16 bit a 44100, 16 bit e un solo canale.
    &[9, 4, 3, 0, 0, 1, 2, 0, 0],
    &[9, 4, 3, 1, 2, 1, 2, 0, 0],
    &[7, 0x24, 1, 1, 1, 1, 0],
    &[14, 0x24, 2, 1, 2, 3, 24, 2, 0x44, 0xac, 0, 0x80, 0xbb, 0],
    &[9, 5, 3, 0x05, 0x26, 1, 1, 0, 0x84],
    &[7, 0x25, 1, 1, 0, 0, 0],
    &[9, 5, 0x84, 0x01, 3, 0, 1, 4, 0],
    &[9, 4, 3, 2, 2, 1, 2, 0, 0],
    &[7, 0x24, 1, 1, 1, 1, 0],
    &[11, 0x24, 2, 1, 2, 2, 16, 1, 0x44, 0xac, 0],
    &[9, 5, 3, 0x05, 196, 0, 1, 0, 0x84],
    &[7, 0x25, 1, 1, 0, 0, 0],
    &[9, 4, 3, 3, 2, 1, 2, 0, 0],
    &[7, 0x24, 1, 1, 1, 1, 0],
    &[14, 0x24, 2, 1, 2, 2, 16, 0, 0x40, 0x1f, 0, 0, 0x77, 1],
    &[9, 5, 3, 0x05, 196, 0, 1, 0, 0x84],
    &[7, 0x25, 1, 1, 0, 0, 0],
    &[9, 5, 0x84, 0x01, 3, 0, 1, 4, 0],
    &[9, 4, 3, 4, 1, 1, 2, 0, 0],
    &[7, 0x24, 1, 1, 1, 1, 0],
    &[11, 0x24, 2, 1, 1, 2, 16, 1, 0x80, 0xbb, 0],
    &[9, 5, 3, 0x09, 98, 0, 1, 0, 0],
    // Ingresso con un solo canale.
    &[9, 4, 4, 0, 0, 1, 2, 0, 0],
    &[9, 4, 4, 1, 1, 1, 2, 0, 0],
    &[7, 0x24, 1, 11, 1, 1, 0],
    &[11, 0x24, 2, 1, 1, 2, 16, 1, 0x80, 0xbb, 0],
    &[9, 5, 0x82, 0x0d, 100, 0, 1, 0, 0],
    &[7, 0x25, 1, 0, 0, 0, 0],
    // Pulsanti del volume.
    &[9, 4, 5, 0, 1, 3, 0, 0, 0],
];

fn assemble(parts: &[&[u8]]) -> Vec<u8> {
    let body = parts.concat();
    let mut data = vec![9, 2, 0, 0, 2, 1, 0, 0x80, 50];
    data.extend(body);
    let length = data.len() as u16;
    data[2..4].copy_from_slice(&length.to_le_bytes());
    data
}

fn read(data: &[u8]) -> Option<Function> {
    Function::read(&Configuration::read(data)?)
}

fn controls(function: &Function) -> Vec<Control> {
    (0..).map_while(|index| function.control(index)).collect()
}

#[test]
fn speakers_are_recognized() {
    let function = read(&assemble(SPEAKERS)).unwrap();
    assert_eq!((function.interface, function.capture), (0, None));
    let stream = function.playback.unwrap();
    assert_eq!((stream.interface, stream.alternate), (1, 1));
    assert_eq!(
        stream.format,
        Format {
            channels: 2,
            width: 2
        }
    );
    assert_eq!((stream.endpoint.number, stream.endpoint.packet), (1, 192));
    assert!(!stream.has_rate && stream.feedback.is_none());
    assert_eq!(
        controls(&function),
        [
            Control::Mute {
                unit: 2,
                channel: 0
            },
            Control::Volume {
                unit: 2,
                channel: 1
            },
            Control::Volume {
                unit: 2,
                channel: 2
            },
        ]
    );
}

#[test]
fn best_variants_and_controls_of_a_headset_are_found() {
    let function = read(&assemble(HEADSET)).unwrap();
    assert_eq!(function.interface, 2);
    let playback = function.playback.unwrap();
    // Quella a 44100 non va bene, quella a 24 bit occupa di più.
    assert_eq!((playback.interface, playback.alternate), (3, 3));
    assert!(playback.has_rate);
    let feedback = playback.feedback.unwrap();
    assert_eq!((feedback.number, feedback.packet), (4, 3));
    let capture = function.capture.unwrap();
    assert_eq!((capture.interface, capture.alternate), (4, 1));
    assert_eq!(capture.format.channels, 1);
    assert_eq!(capture.endpoint.address(), 0x82);
    assert_eq!(
        controls(&function),
        [
            Control::Mute {
                unit: 6,
                channel: 0
            },
            Control::Volume {
                unit: 6,
                channel: 1
            },
            Control::Volume {
                unit: 6,
                channel: 2
            },
            Control::Select { unit: 8, input: 1 },
            Control::Mute {
                unit: 10,
                channel: 0
            },
            Control::Volume {
                unit: 10,
                channel: 0
            },
        ]
    );
}

#[test]
fn other_devices_are_refused() {
    let without = |unwanted: usize| {
        let parts = SPEAKERS.iter().enumerate();
        let parts = parts.filter(|(index, _)| *index != unwanted);
        assemble(&parts.map(|(_, part)| *part).collect::<Vec<_>>())
    };
    // Senza terminali, unità, varianti o canali non resta un percorso.
    for part in [1, 2, 3, 4, 6, 7, 8, 9] {
        assert_eq!(read(&without(part)), None, "senza la parte {part}");
    }
    let mut version_2 = assemble(SPEAKERS);
    version_2[9 + 9 + 4] = 2;
    assert_eq!(read(&version_2), None);
}

#[test]
fn endless_paths_are_abandoned() {
    // Ogni mixer riceve da sé stesso molte volte.
    let mut mixer = vec![255, 0x24, 4, 2, 200];
    mixer.resize(255, 2);
    let mut parts = SPEAKERS.to_vec();
    parts[3] = &mixer;
    assert_eq!(read(&assemble(&parts)), None);
}

#[test]
fn altered_descriptions_are_harmless() {
    for parts in [SPEAKERS, HEADSET] {
        let good = assemble(parts);
        for index in 0..good.len() {
            for value in [0, 1, 2, 3, 0x7f, 0x80, 0xff, good[index] ^ 1] {
                let mut data = good.clone();
                data[index] = value;
                if let Some(function) = read(&data) {
                    let streams = [function.playback, function.capture];
                    for stream in streams.into_iter().flatten() {
                        assert!((1..=8).contains(&stream.format.channels));
                        assert!((2..=4).contains(&stream.format.width));
                    }
                }
            }
            let _ = read(&good[..index]);
        }
    }
}

fn sound(number: usize) -> Period {
    core::array::from_fn(|index| {
        let value = (number * PERIOD + index) as i16;
        [value, value.wrapping_neg()]
    })
}

#[test]
fn sound_survives_packets_of_any_length() {
    for (channels, width) in [(2, 2), (2, 3), (2, 4), (6, 2), (1, 2)] {
        let format = Format { channels, width };
        let mut packer = Packer::new(format);
        let mut assembler = Assembler::new(format);
        let (mut sent, mut ended) = (0, 0);
        let mut received = Vec::new();
        'all: for count in [48, 47, 49, 48, 1, 0, 6].into_iter().cycle() {
            let mut packet = [0xaa; 49 * 24];
            let packet = &mut packet[..count * format.frame_length()];
            let ends = loop {
                if let Some(ends) = packer.fill(packet, count) {
                    break ends;
                }
                if sent == 20 {
                    break 'all;
                }
                packer.add(&encode(&sound(sent)));
                sent += 1;
            };
            ended += usize::from(ends);
            assembler
                .add::<()>(packet, |period| {
                    received.push(decode(period));
                    Ok(())
                })
                .unwrap();
            assert_eq!(received.len(), ended);
        }
        assert!(ended >= 19);
        for (number, period) in received.iter().enumerate() {
            let expected = if channels == 1 {
                // La media dei due canali opposti.
                [[0; 2]; PERIOD]
            } else {
                sound(number)
            };
            assert_eq!(*period, expected);
        }
    }
}

#[test]
fn silence_is_not_awaited() {
    let format = Format {
        channels: 2,
        width: 2,
    };
    let mut packer = Packer::new(format);
    let mut packet = [0xaa; PERIOD_LENGTH];
    assert_eq!(packer.fill(&mut packet, PERIOD), None);
    packer.add_silence();
    assert_eq!(packer.fill(&mut packet, PERIOD), Some(0));
    assert_eq!(packet, [0; PERIOD_LENGTH]);
    packer.add(&encode(&sound(1)));
    assert_eq!(packer.fill(&mut packet, PERIOD), Some(1));
    assert_eq!(decode(&packet), sound(1));
}

#[test]
fn one_channel_is_heard_on_both_sides() {
    let format = Format {
        channels: 1,
        width: 2,
    };
    let mut target = [0; 2];
    let mut packer = Packer::new(format);
    packer.add(&encode(&[[1000, 500]; PERIOD]));
    assert_eq!(packer.fill(&mut target, 1), Some(0));
    assert_eq!(i16::from_le_bytes(target), 750);
    let mut assembler = Assembler::new(format);
    let mut received = None;
    let data = [0x34, 0x12].repeat(PERIOD);
    let result = assembler.add::<()>(&data, |period| {
        received = Some(decode(period));
        Ok(())
    });
    assert_eq!(result, Ok(()));
    assert_eq!(received, Some([[0x1234; 2]; PERIOD]));
}

#[test]
fn packets_follow_the_clock_of_the_device() {
    let total = |pace: &mut Pace, packets| (0..packets).map(|_| pace.next_packet()).sum::<usize>();
    let mut pace = Pace::new(1000, true);
    assert_eq!(total(&mut pace, 1000), 48_000);
    // Un campione in più ogni dieci pacchetti.
    let value = ((481 << 14) / 10_u32).to_le_bytes();
    pace.adjust(&value[..3]);
    assert!((48_099..=48_100).contains(&total(&mut pace, 1000)));
    assert_eq!(pace.largest(), 49);
    // Valori impossibili, o troppo corti.
    for data in [&[0; 3][..], &[0xff; 3], &[0, 0], &[]] {
        pace.adjust(data);
    }
    assert!((48_099..=48_100).contains(&total(&mut pace, 1000)));

    // Ad alta velocità il valore riguarda un ottavo di millisecondo.
    for packets in [8000, 1000] {
        let mut pace = Pace::new(packets, false);
        pace.adjust(&((61 << 16) / 10_u32 - 0x1800).to_le_bytes());
        let count = total(&mut pace, packets);
        assert!((48_040..48_070).contains(&count), "{count}");
        assert!((0..packets).all(|_| pace.next_packet() <= pace.largest()));
    }
}

#[test]
fn requests_reach_the_right_unit() {
    let (request, data) = set_volume(2, 6, 1, 0);
    assert_eq!(request.encode().to_le_bytes(), [0x21, 1, 1, 2, 2, 6, 2, 0]);
    assert_eq!(data, [0; 2]);
    let request = read_highest_volume(2, 6, 1);
    assert_eq!(
        request.encode().to_le_bytes(),
        [0xa1, 0x83, 1, 2, 2, 6, 2, 0]
    );
    let (request, data) = set_mute(0, 2, 0, false);
    assert_eq!(request.encode().to_le_bytes(), [0x21, 1, 0, 1, 0, 2, 1, 0]);
    assert_eq!(data, [0]);
    let (request, data) = select(2, 8, 1);
    assert_eq!(request.encode().to_le_bytes(), [0x21, 1, 0, 0, 2, 8, 1, 0]);
    assert_eq!(data, [1]);
    let endpoint = read(&assemble(HEADSET)).unwrap().playback.unwrap().endpoint;
    let (request, data) = set_rate(&endpoint);
    assert_eq!(request.encode().to_le_bytes(), [0x22, 1, 0, 1, 3, 0, 3, 0]);
    assert_eq!(data, [0x80, 0xbb, 0]);
}
