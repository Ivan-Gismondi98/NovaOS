//! Messaggi tra programmi. Un messaggio accettato deve potersi scrivere di nuovo, e avere lo stesso significato.

use nova_app_protocol as applications;
use nova_audio_protocol as audio;
use nova_block as block;
use nova_clock_protocol as clock;
use nova_display_protocol as display;
use nova_driver_manifest as driver;
use nova_ethernet as ethernet;
use nova_file_protocol as files;
use nova_identity_protocol as identity;
use nova_input as input;
use nova_net_protocol as net;
use nova_package_protocol as packages;
use nova_permissions as permissions;
use nova_preferences::protocol as preferences;
use nova_screen as screen;
use nova_secrets_protocol as secrets;
use nova_sound as sound;
use nova_supervision as supervision;
use nova_system_sounds::protocol as sounds;
use nova_update_protocol as updates;
use nova_volumes as volumes;

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "messaggi",
        seeds: messages,
        run: read_message,
        is_fixed: false,
    },
    Target {
        name: "descrizioni",
        seeds: descriptions,
        run: read_description,
        is_fixed: false,
    },
];

/// Spazio per il messaggio più lungo.
const ROOM: usize = 16 << 10;

/// Il tipo sta nei primi quattro byte, seguiti dal contenuto.
fn messages() -> Vec<Vec<u8>> {
    let mut seeds = Vec::new();
    let bases = [
        0,
        0x5550_0000,
        0x434c_0000,
        0x5345_0000,
        0x4944_0000,
        0x4155_0000,
        0x5359_0000,
        0x5356_0000,
        0x5343_0000,
        0x5245_0000,
        0x504b_0000,
        0x5046_0000,
        0x5045_0000,
        0x4e54_0000,
        0x464f_0000,
        0x464c_0000,
    ];
    let bodies: [&[u8]; 6] = [&[], &[0], &[1; 4], &[0; 16], &[1; 40], b"\x04nome\x04nome"];
    for base in bases {
        for kind in 0..if base == 0 { 40 } else { 10 } {
            for body in bodies {
                seeds.push([&(base + kind as u32).to_le_bytes(), body].concat());
            }
        }
    }
    seeds
}

/// Controlla che un messaggio letto si possa scrivere e rileggere. `$pair` trasforma il risultato della scrittura.
macro_rules! check {
    ($kind:expr, $data:expr, $message:ty, $length:expr, $pair:expr) => {
        // Chi riceve ha posto solo per i messaggi ammessi.
        if $data.len() <= $length
            && let Some(message) = <$message>::decode($kind, $data)
        {
            let mut buffer = [0; $length];
            let written = $pair(message.encode(&mut buffer));
            let Some((kind, length)) = written else {
                panic!("messaggio accettato ma non scrivibile: {message:?}");
            };
            assert_eq!(<$message>::decode(kind, &buffer[..length]), Some(message));
        }
    };
}

fn read_message(data: &[u8]) {
    let Some((kind, data)) = data.split_first_chunk() else {
        return;
    };
    let kind = u32::from_le_bytes(*kind);
    let maybe = |written: Option<(u32, usize)>| written;
    let always = |written: (u32, usize)| Some(written);
    check!(
        kind,
        data,
        applications::Request<'_>,
        applications::MAX_LENGTH,
        maybe
    );
    check!(
        kind,
        data,
        applications::Reply,
        applications::MAX_LENGTH,
        maybe
    );
    check!(
        kind,
        data,
        packages::Request<'_>,
        packages::MAX_LENGTH,
        maybe
    );
    check!(kind, data, packages::Reply, ROOM, maybe);
    check!(kind, data, audio::Request, audio::MAX_LENGTH, always);
    check!(kind, data, sounds::Request<'_>, sounds::MAX_LENGTH, always);
    check!(kind, data, sounds::Reply<'_>, sounds::MAX_LENGTH, always);
    check!(
        kind,
        data,
        display::Request,
        display::MAX_REQUEST_LENGTH,
        always
    );
    check!(kind, data, block::Request, block::MAX_LENGTH, always);
    check!(kind, data, screen::Request, screen::MAX_LENGTH, always);
    check!(kind, data, net::Request<'_>, net::MAX_LENGTH, always);
    check!(kind, data, identity::Reply, ROOM, maybe);
    check!(
        kind,
        data,
        permissions::Request<'_>,
        permissions::MAX_LENGTH,
        maybe
    );
    check!(
        kind,
        data,
        permissions::Reply,
        permissions::MAX_LENGTH,
        maybe
    );
    check!(kind, data, clock::Request<'_>, clock::MAX_LENGTH, always);
    check!(kind, data, clock::Reply, clock::MAX_LENGTH, always);
    check!(kind, data, updates::Request, updates::MAX_LENGTH, always);
    check!(kind, data, updates::Reply, ROOM, always);
    check!(kind, data, files::Request<'_>, files::MAX_LENGTH, maybe);
    check!(kind, data, files::Reply, files::MAX_LENGTH, always);
    let _ = secrets::Request::decode(kind, data);
    let _ = secrets::Reply::decode(kind, data);
    let _ = identity::Request::decode(kind, data);
    let _ = preferences::Request::decode(kind, data);
    let _ = preferences::Reply::decode(kind, data);
    let _ = applications::Ended::decode(kind, data);
}

fn descriptions() -> Vec<Vec<u8>> {
    let mut seeds: Vec<Vec<u8>> = (0..64).map(|length| vec![1; length]).collect();
    seeds.extend((0..16).map(|length| vec![0; length]));
    seeds
}

fn read_description(data: &[u8]) {
    let _ = supervision::Definition::decode(data);
    let _ = driver::Manifest::decode(data);
    let _ = block::Description::decode(data);
    let _ = ethernet::Description::decode(data);
    let _ = input::Description::decode(data);
    let _ = screen::Description::decode(data);
    let _ = sound::Description::decode(data);
    let _ = sound::Name::decode(data);
    let _ = audio::Device::decode(data);
    let _ = audio::Status::decode(data);
    let _ = net::Status::decode(data);
    let _ = net::decode_address(data);
    let _ = volumes::OpenRequest::decode(data);
    let _ = volumes::Volume::decode(data);
    if let Some(events) = display::decode_events(data) {
        let _ = events.count();
    }
    if let Some(data) = data.first_chunk() {
        let _ = input::Event::decode(data);
    }
    let mut left = data;
    while let Some((_, _, _, rest)) = files::entries::decode(left) {
        assert!(rest.len() < left.len(), "elenco senza fine");
        left = rest;
    }
}
