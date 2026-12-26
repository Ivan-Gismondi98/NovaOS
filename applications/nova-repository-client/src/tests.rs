use std::io::Write;
use std::net::TcpListener;
use std::thread;

use nova_app_manifest::Manifest;
use nova_package::{File, Fingerprint, SecretKey};

use super::*;

const NOW: u64 = 1_800_000_000;
const CONTENT: &[u8] = b"programma di prova";

/// Server che risponde a ogni connessione con la risposta successiva.
fn serve(responses: Vec<Vec<u8>>) -> Address {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}/archivio", listener.local_addr().unwrap());
    thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 1024];
            let count = stream.read(&mut request).unwrap();
            assert!(request[..count].starts_with(b"GET /archivio/"));
            // Il client può chiudere prima della fine.
            let _ = stream.write_all(&response);
        }
    });
    Address::parse(&address).unwrap()
}

fn response(content: &[u8]) -> Vec<u8> {
    let header = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
        content.len()
    );
    [header.as_bytes(), content].concat()
}

fn package(version: &str, key: &SecretKey) -> (Vec<u8>, Entry) {
    let manifest =
        format!("identificativo = editor\nnome = Editor\nversione = {version}\neditore = Anna\n");
    let mut fingerprint = Fingerprint::default();
    fingerprint.update(CONTENT);
    let mut files = [File {
        path: "programma".into(),
        length: CONTENT.len() as u64,
        fingerprint: fingerprint.finish(),
    }];
    let mut data = nova_package::build(&manifest, &mut files, key).unwrap();
    data.extend(CONTENT);
    let entry = Entry {
        manifest: Manifest::parse(&manifest).unwrap(),
        manifest_text: manifest,
        key: key.public(),
        length: data.len() as u64,
        path: "editor.nova".into(),
    };
    (data, entry)
}

#[test]
fn an_index_is_downloaded_and_checked() {
    let key = SecretKey::new(&[1; 32]);
    let mut original = Index {
        name: "Prova".into(),
        number: 3,
        expires: NOW + 1,
        entries: vec![package("1.0.0", &key).1],
    };
    let data = original.build(&key).unwrap();
    let mut long = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
        MAX_LENGTH + 1
    );
    long.push('x');
    let mut short = response(&data);
    short.pop();
    let address = serve(vec![response(&data), response(&data), long.into(), short]);
    let public = key.public();
    assert_eq!(index(&address, &public, 3, NOW).unwrap(), original);
    let old = index(&address, &public, 4, NOW);
    assert!(matches!(
        old,
        Err(Error::Index(nova_repository::Error::Old))
    ));
    assert!(matches!(
        index(&address, &public, 0, NOW),
        Err(Error::Response)
    ));
    assert!(matches!(
        index(&address, &public, 0, NOW),
        Err(Error::Network(_))
    ));
}

#[test]
fn only_the_listed_package_is_accepted() {
    let key = SecretKey::new(&[1; 32]);
    let (data, entry) = package("1.1.0", &key);
    // Una versione precedente, vera ma non più indicata, e una di un'altra persona.
    let (old, _) = package("1.0.0", &key);
    let (stranger, _) = package("1.1.0", &SecretKey::new(&[2; 32]));
    let mut cut = response(&data);
    cut.pop();
    let address = serve(vec![
        response(&data),
        response(&old),
        response(&stranger),
        cut,
    ]);

    let mut first = download(&address, &entry).unwrap();
    let mut content = Vec::new();
    first.read_to_end(&mut content).unwrap();
    assert_eq!(
        (&first.head[..], &content[..]),
        (&data[..first.head.len()], CONTENT)
    );
    for _ in 0..2 {
        assert!(matches!(download(&address, &entry), Err(Error::Mismatch)));
    }
    let mut last = download(&address, &entry).unwrap();
    let error = last.read_to_end(&mut content).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
}
