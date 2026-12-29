//! Valori pubblicati nella norma 802.11 e casi che dall'esterno non si possono costruire.

use zeroize::Zeroizing;

use crate::cipher::{Receiver, Sender, key_index};
use crate::elements::{
    Agreement, Offer, RSN, RSN_EXTENSION, Security, Ssid, Unsupported, VENDOR, push, request,
    security,
};
use crate::frame::{Address, Frame, ethernet};
use crate::keys::{Passphrase, expand_sha1};

fn hex(text: &str) -> Vec<u8> {
    let digits: Vec<_> = text
        .chars()
        .filter_map(|digit| digit.to_digit(16))
        .map(|digit| u8::try_from(digit).unwrap())
        .collect();
    digits
        .chunks(2)
        .map(|pair| pair[0] << 4 | pair[1])
        .collect()
}

fn key(text: &str) -> [u8; 16] {
    hex(text).try_into().unwrap()
}

/// 802.11, allegato J.4.2.
#[test]
fn passphrases_match_the_standard() {
    for (text, name, expected) in [
        (
            "password",
            "IEEE",
            "f42c6fc52df0ebef9ebb4b90b38a5f902e83fe1b135a70e23aed762e9710a12e",
        ),
        (
            "ThisIsAPassword",
            "ThisIsASSID",
            "0dc0d6eb90555ed6419756b9a15ec3e3209b63df707dd508d14581f8982721af",
        ),
        (
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ",
            "becb93866bb8c3832cb777c2f559807c8c59afcb6eae734885001300a981cc62",
        ),
    ] {
        let name = Ssid::new(name.as_bytes()).unwrap();
        let expected = hex(expected);
        assert_eq!(&Passphrase::new(text, &name).unwrap().master[..], expected);
    }
}

#[test]
fn only_valid_passphrases_are_accepted() {
    let name = Ssid::new(b"casa").unwrap();
    let digits = "0123456789abcdefABCDEF0123456789".repeat(2);
    let whole = Passphrase::new(&digits, &name).unwrap();
    assert_eq!(whole.master[..11], hex(&digits)[..11]);
    let long = "a".repeat(64) + "a";
    for wrong in [
        "",
        "sette77",
        "perché no",
        "tab\tulata",
        &long,
        &"g".repeat(64),
    ] {
        assert!(Passphrase::new(wrong, &name).is_none(), "{wrong}");
    }
    assert_eq!(format!("{whole:?}"), "Passphrase(nascosta)");
}

/// 802.11, allegato J.3.
#[test]
fn key_expansion_matches_the_standard() {
    let mut output = [0; 24];
    expand_sha1(&[0x0b; 20], b"prefix", b"Hi There", &mut output);
    assert_eq!(
        output[..],
        hex("bcd4c650b30b9684951829e0d75f9d54b862175ed9f00606")
    );
}

/// 802.11, allegato J.6.4.
#[test]
fn ccmp_matches_the_standard() {
    let traffic = key("c97c1f67ce371185514a8a19f2bdd52f");
    let data = hex("f8ba1a55d02f85ae967bb62fb6cda8eb7e78a050");
    let sealed = hex(
        "0848c32c0fd2e128a57c5030f1844408abaea5b8fcba8033 0ce70020769703b5
         f3d0a2fe9a3dbf2342a643e43246e80c3c04d019 7845ce0b16f97623",
    );
    let frame = Frame::parse(&sealed).unwrap();
    assert_eq!(key_index(frame.body), Some(0));

    let mut receiver = Receiver::new(Zeroizing::new(traffic), 0xb503_9776_e70b);
    assert_eq!(receiver.open(&frame).unwrap(), data);
    assert!(receiver.open(&frame).is_none(), "messaggio ripetuto");
}

#[test]
fn altered_messages_are_refused() {
    let traffic = [7; 16];
    let (to, from) = (Address([2; 6]), Address([4; 6]));
    let head = crate::frame::header(0x0108, [to, from, to], 9);
    let sealed = Sender::new(&traffic).seal(head, b"dati").unwrap();
    for at in 0..sealed.len() {
        for bit in 0..8 {
            let mut altered = sealed.clone();
            altered[at] ^= 1 << bit;
            let opened = Frame::parse(&altered)
                .filter(Frame::is_protected)
                .and_then(|frame| Receiver::new(Zeroizing::new(traffic), 0).open(&frame));
            // Non sono autenticati: ripetizione, risparmio e altri dati nel secondo byte, durata,
            // numero di sequenza, byte riservato e indice della chiave, che si controlla prima.
            let is_free = at == 1 && matches!(bit, 3..=5)
                || matches!(at, 2 | 3 | 23 | 26 | 27)
                || at == 22 && bit > 3
                || at == 0 && matches!(bit, 4..=6);
            assert!(opened.is_none() || is_free, "byte {at}, bit {bit}");
        }
    }
}

fn rsn(group: u8, cipher: u8, agreements: &[u8], capabilities: u16) -> Vec<u8> {
    let mut body = vec![1, 0, 0, 0x0f, 0xac, group, 1, 0, 0, 0x0f, 0xac, cipher];
    body.extend(u16::try_from(agreements.len()).unwrap().to_le_bytes());
    for kind in agreements {
        body.extend([0, 0x0f, 0xac, *kind]);
    }
    body.extend(capabilities.to_le_bytes());
    let mut bytes = Vec::new();
    push(&mut bytes, RSN, &body);
    bytes
}

#[test]
fn protections_are_recognized() {
    use Security::{Open, Unsupported as No, Wpa2, Wpa3};
    let mut old = Vec::new();
    push(&mut old, VENDOR, &[0, 0x50, 0xf2, 1, 1, 0]);
    let none = Offer::default();
    let wpa2 = |agreement, protects| Offer {
        wpa2: Some(agreement),
        protects,
        ..none
    };
    let wpa3 = |wpa2, is_direct| Offer {
        wpa2,
        has_wpa3: true,
        is_direct,
        protects: true,
    };
    let direct = [rsn(4, 4, &[8], 0xc0), vec![RSN_EXTENSION, 1, 0x20]].concat();
    let mut codes = rsn(4, 4, &[8], 0xc0);
    codes[1] += 6;
    let with_codes = |kind: u8| [&codes[..], &[0, 0, 0, 0x0f, 0xac, kind]].concat();
    for (elements, has_privacy, expected, offer) in [
        (vec![], false, Open, none),
        (vec![], true, No(Unsupported::Obsolete), none),
        (old, true, No(Unsupported::Obsolete), none),
        (rsn(4, 4, &[2], 0), true, Wpa2, wpa2(Agreement::Sha1, false)),
        (
            rsn(4, 4, &[2, 6], 0),
            true,
            Wpa2,
            wpa2(Agreement::Sha256, false),
        ),
        (
            rsn(4, 4, &[6], 0xc0),
            true,
            Wpa2,
            wpa2(Agreement::Sha256, true),
        ),
        (
            rsn(4, 4, &[2, 8], 0x80),
            true,
            Wpa3,
            wpa3(Some(Agreement::Sha1), false),
        ),
        // WPA3 senza la protezione dei messaggi di controllo non esiste.
        (
            rsn(4, 4, &[2, 8], 0),
            true,
            Wpa2,
            wpa2(Agreement::Sha1, false),
        ),
        (rsn(4, 4, &[8], 0xc0), true, Wpa3, wpa3(None, false)),
        (direct, true, Wpa3, wpa3(None, true)),
        (with_codes(6), true, Wpa3, wpa3(None, false)),
        (with_codes(12), true, No(Unsupported::Unknown), none),
        (rsn(4, 4, &[1], 0), true, No(Unsupported::Enterprise), none),
        (rsn(2, 4, &[2], 0), true, No(Unsupported::Obsolete), none),
        (rsn(4, 9, &[2], 0), true, No(Unsupported::Unknown), none),
        (vec![RSN, 2, 9, 0], true, No(Unsupported::Unknown), none),
        (vec![RSN, 2, 1, 0], true, No(Unsupported::Enterprise), none),
        (
            vec![RSN, 8, 1, 0, 0, 0x0f, 0xac, 4, 0xff, 0xff],
            true,
            No(Unsupported::Unknown),
            none,
        ),
    ] {
        assert_eq!(security(&elements, has_privacy), (expected, offer));
    }
    for (request, expected) in [
        (
            request(Agreement::Sha1, false, false),
            (Wpa2, wpa2(Agreement::Sha1, false)),
        ),
        (
            request(Agreement::Sae, true, true),
            (Wpa3, wpa3(None, true)),
        ),
    ] {
        assert_eq!(security(&request, true), expected);
    }
}

#[test]
fn names_cannot_hide_characters() {
    for (bytes, shown) in [
        (&b"Casa"[..], "Casa"),
        ("Perché 🏠".as_bytes(), "Perché 🏠"),
        (b"a\nb\xff", "a\u{fffd}b\u{fffd}"),
        ("Ca\u{200b}sa\u{202e}".as_bytes(), "Ca\u{fffd}sa\u{fffd}"),
    ] {
        assert_eq!(Ssid::new(bytes).unwrap().to_string(), shown);
    }
    assert!(Ssid::new(&[]).is_none() && Ssid::new(&[b'a'; 33]).is_none());
    assert!(Ssid::announced(&[0; 8]).is_none());
}

#[test]
fn packets_have_a_type_and_a_limit() {
    let (to, from) = (Address([2; 6]), Address([4; 6]));
    assert_eq!(ethernet(to, from, [8, 0], &[0; 1500]).unwrap().len(), 1514);
    assert!(ethernet(to, from, [8, 0], &[0; 1501]).is_none());
    assert!(ethernet(to, from, [5, 0xff], &[]).is_none());
}
