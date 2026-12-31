use std::io::Write;
use std::net::TcpListener;
use std::thread;

use nova_package::SecretKey;

use super::*;

const NOW: u64 = 1_800_000_000;
const CURRENT: Version = [1, 0, 0];

/// Server che risponde a ogni connessione con il contenuto successivo. Il numero indica quanti byte togliere.
fn serve(responses: Vec<(Vec<u8>, usize)>) -> Source {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for (content, missing) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let _ = stream.read(&mut request).unwrap();
            let length = content.len();
            let header = format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\n\r\n");
            // Il client può chiudere prima della fine.
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&content[..length - missing]);
        }
    });
    let key = key(1).public();
    Source::parse(&format!("http://{address}/sistema {key}\n")).unwrap()
}

fn key(byte: u8) -> SecretKey {
    SecretKey::new(&[byte; 32])
}

fn image(version: Version, signer: u8) -> Vec<u8> {
    let parts: [&[u8]; 2] = [&[1; 1000], &[2; 2000]];
    nova_system_image::build(version, Processor::OWN, parts, &key(signer)).unwrap()
}

fn announce(version: Version, length: usize) -> Announcement {
    Announcement {
        processor: Processor::OWN,
        version,
        expires: NOW + 1,
        length: length as u64,
    }
}

#[test]
fn only_newer_versions_are_offered() {
    for (version, is_newer) in [([1, 0, 1], true), (CURRENT, false), ([0, 9, 9], false)] {
        let announcement = announce(version, 1);
        let source = serve(vec![(announcement.build(&key(1)).into(), 0)]);
        let found = source.check(CURRENT, NOW).unwrap();
        assert_eq!(found, is_newer.then_some(announcement));
    }
}

#[test]
fn wrong_announcements_are_refused() {
    let data = announce([2, 0, 0], 1).build(&key(1));
    let source = serve(vec![
        (data.into(), 0),
        (announce([2, 0, 0], 1).build(&key(2)).into(), 0),
        (data[1..].into(), 0),
        (data.into(), 1),
    ]);
    let check = |now| source.check(CURRENT, now).unwrap_err();
    let refused = |error, expected| {
        assert!(matches!(error, Error::Announcement(error) if error == expected));
    };
    refused(check(NOW + 1), AnnouncementError::Expired);
    refused(check(NOW), AnnouncementError::Signature);
    refused(check(NOW), AnnouncementError::Format);
    assert!(matches!(check(NOW), Error::Download(_)));
}

#[test]
fn the_image_must_be_the_announced_one() {
    let expected = image([1, 1, 0], 1);
    let announcement = announce([1, 1, 0], expected.len());
    let source = serve(vec![
        (expected.clone(), 0),
        (image([1, 0, 9], 1), 0),
        (image([1, 1, 0], 2), 0),
        ([&expected[..], &[0]].concat(), 0),
        // Interrotta prima della fine: alla ripresa arriva di nuovo il file intero, che non si può accodare.
        (expected.clone(), 1),
        (expected.clone(), 0),
    ]);
    let mut download = source.download(&announcement).unwrap();
    let mut data = download.head.clone();
    download.read_to_end(&mut data).unwrap();
    assert!(data == expected);

    let refused = || source.download(&announcement).err().unwrap();
    assert!(matches!(refused(), Error::Mismatch));
    assert!(matches!(refused(), Error::Image(ImageError::Signature)));
    assert!(matches!(refused(), Error::Mismatch));
    let mut short = source.download(&announcement).unwrap();
    let error = short.read_to_end(&mut Vec::new()).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
}
