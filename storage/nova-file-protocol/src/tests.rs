use nova_vfs::Node;

use super::*;

const INFO: Info = Info {
    node: Node(0x0102_0304_0506_0708),
    kind: Kind::Directory,
    length: u64::MAX,
    modified: 1_790_000_000,
};
const TRANSFER: Transfer = Transfer {
    file: 1,
    position: 1 << 40,
    offset: 4096,
    length: 65536,
};

const REQUESTS: [Request<'_>; 15] = [
    Request::Attach,
    Request::Space,
    Request::Open {
        options: Options {
            access: Access::ALL,
            create: true,
            create_new: false,
            truncate: true,
            append: false,
        },
        path: b"cartella/file",
    },
    Request::Close { file: 7 },
    Request::Read(TRANSFER),
    Request::Write(TRANSFER),
    Request::Info { file: u32::MAX },
    Request::SetLength {
        file: 3,
        length: 1 << 33,
    },
    Request::List {
        file: 4,
        position: Position::At([5, u64::MAX]),
        offset: 0,
        length: 4096,
    },
    Request::CreateDirectory { path: b"nuova" },
    Request::Remove {
        kind: Kind::Directory,
        path: b"",
    },
    Request::Rename {
        from: &[b'a'; 500],
        to: &[b'b'; 460],
    },
    Request::RenameNew {
        from: b"uno",
        to: b"due",
    },
    Request::Sync,
    Request::Share {
        access: Access::READ,
        path: &[0xff; MAX_PATH],
    },
];

#[test]
fn requests_survive_the_conversion() {
    for request in REQUESTS {
        let mut buffer = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut buffer).unwrap();
        assert_eq!(Request::decode(kind, &buffer[..length]), Some(request));
        // Ogni byte conta: né meno, né di più.
        for length in (0..length).chain([length + 1]) {
            let decoded = buffer
                .get(..length)
                .and_then(|data| Request::decode(kind, data));
            assert_eq!(decoded, None, "{request:?} {length}");
        }
    }
    for kind in [0, 15, u32::MAX] {
        assert_eq!(Request::decode(kind, &[]), None);
    }
}

#[test]
fn long_paths_are_refused() {
    let mut buffer = [0; MAX_LENGTH];
    let long = [b'a'; MAX_PATH + 1];
    let request = Request::CreateDirectory { path: &long };
    assert_eq!(request.encode(&mut buffer), None);
    let (from, to) = long.split_at(400);
    assert_eq!(Request::Rename { from, to }.encode(&mut buffer), None);
    // Chi scrive il messaggio a mano ottiene lo stesso rifiuto.
    buffer[..2].copy_from_slice(&(MAX_PATH as u16 + 1).to_le_bytes());
    assert_eq!(Request::decode(10, &buffer[..MAX_PATH + 3]), None);
}

#[test]
fn unknown_values_are_refused() {
    // Opzioni, diritti, tipo di elemento e posizione.
    assert_eq!(Request::decode(3, &[1 << 6, 0, 0]), None);
    assert_eq!(Request::decode(14, &[4, 0, 0]), None);
    assert_eq!(Request::decode(11, &[3, 0, 0]), None);
    let mut list = [0; 29];
    assert!(Request::decode(9, &list).is_some());
    list[4] = 3;
    assert_eq!(Request::decode(9, &list), None);
    list[4] = 0;
    list[5] = 1;
    assert_eq!(Request::decode(9, &list), None);
}

#[test]
fn replies_survive_the_conversion() {
    let errors = ERRORS.map(Reply::Error);
    let replies = [
        Reply::Done,
        Reply::Space(Space { total: 2, free: 1 }),
        Reply::Opened {
            file: 9,
            info: INFO,
        },
        Reply::Info(INFO),
        Reply::Count(12),
        Reply::Listed {
            position: Position::End,
            length: 30,
        },
        Reply::Shared,
    ];
    for reply in replies.into_iter().chain(errors) {
        let mut buffer = [0; MAX_LENGTH];
        let (kind, length) = reply.encode(&mut buffer);
        assert_eq!(Reply::decode(kind, &buffer[..length]), Some(reply));
    }
    assert_eq!(Reply::decode(8, &[ERRORS.len() as u8]), None);
    assert_eq!(Reply::decode(0, &[]), None);
}

#[test]
fn entries_survive_the_conversion() {
    let mut buffer = [0; 300];
    let first = entries::encode(&mut buffer, b"uno", Node(5), Kind::File).unwrap();
    let long = [b'x'; 255];
    let second = entries::encode(&mut buffer[first..], &long, Node(6), Kind::Directory);
    let end = first + second.unwrap();
    assert_eq!(
        entries::encode(&mut buffer[end..], &long, Node(7), Kind::File),
        None
    );

    let (name, node, kind, rest) = entries::decode(&buffer[..end]).unwrap();
    assert_eq!((name, node, kind), (&b"uno"[..], Node(5), Kind::File));
    let (name, node, kind, rest) = entries::decode(rest).unwrap();
    assert_eq!((name, node, kind), (&long[..], Node(6), Kind::Directory));
    assert_eq!(entries::decode(rest), None);
    assert_eq!(entries::decode(&buffer[first..end - 1]), None);
}

#[test]
fn access_never_grows() {
    let write = Access {
        read: false,
        write: true,
    };
    let none = Access {
        read: false,
        write: false,
    };
    assert!(Access::ALL.contains(Access::READ) && Access::READ.contains(none));
    assert!(!Access::READ.contains(write) && !write.contains(Access::READ));
    assert!(!Access::READ.contains(Access::ALL));
}
