use super::*;

const DISK: DiskId = [7; 16];
const COPY: CopyId = [3; 12];
const KEY: &str = "0123-4567-89AB-CDEF-GHJK-MNPQ-RSTV-WXYZ-0123";

#[test]
fn requests_survive_the_trip() {
    for request in [
        Request::GetState,
        Request::GetDisk(3),
        Request::GetCopy(700),
        Request::Create(DISK),
        Request::Adopt(DISK, KEY),
        Request::BackUp,
        Request::Restore(COPY, "2026-12-27 10.30"),
        Request::GetRecoveryKey,
        Request::ForgetRecoveryKey,
        Request::Browse(COPY),
        Request::GetItem(COPY, 300, ""),
        Request::GetItem(COPY, 0, "Viaggi/Fiordi è"),
        Request::RestoreItem(COPY, "Copia 3", "Viaggi/mappa.txt"),
    ] {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data).unwrap();
        assert_eq!(Request::decode(kind, &data[..length]), Some(request));
        let ends_with_text = matches!(
            request,
            Request::Adopt(..)
                | Request::Restore(..)
                | Request::GetItem(..)
                | Request::RestoreItem(..)
        );
        if !ends_with_text {
            assert_eq!(Request::decode(kind, &data[..=length]), None);
        }
    }
    let mut data = [0; MAX_LENGTH];
    let long = "0".repeat(MAX_LENGTH);
    assert_eq!(Request::Adopt(DISK, &long).encode(&mut data), None);
}

#[test]
fn replies_survive_the_trip() {
    let state = |activity, outcome| {
        Reply::State(State {
            activity,
            outcome,
            has_archive: true,
            has_recovery_key: false,
            unsuitable: 2,
            revision: 70_000,
        })
    };
    let mut replies = vec![
        Reply::Disk(None),
        Reply::Disk(Some(Disk {
            id: DISK,
            name: "Disco di casa".into(),
            bytes: 1 << 40,
            content: Content::Other,
        })),
        Reply::Copy(None),
        Reply::Copy(Some(Saved {
            id: COPY,
            time: 1_800_000_000,
            files: 3,
            bytes: 5_000,
            skipped: 1,
        })),
        Reply::RecoveryKey(None),
        Reply::RecoveryKey(Some(KEY.into())),
        Reply::Item(None),
        Reply::Item(Some(Item {
            name: "Viaggi".into(),
            kind: ItemKind::Folder,
        })),
        Reply::Item(Some(Item {
            name: "è".repeat(127),
            kind: ItemKind::File { bytes: 1 << 40 },
        })),
        Reply::Accepted,
        Reply::Busy,
        Reply::Refused,
    ];
    replies.extend(ACTIVITIES.map(|activity| state(activity, None)));
    replies.extend(FAILURES.map(|failure| state(Activity::Idle, Some(Outcome::Failed(failure)))));
    for outcome in [
        Outcome::Ready,
        Outcome::Listed,
        Outcome::Copied { skipped: 4 },
        Outcome::Restored {
            files: 9,
            damaged: 1,
        },
    ] {
        replies.push(state(Activity::Idle, Some(outcome)));
    }
    for reply in replies {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = reply.encode(&mut data).unwrap();
        assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
    }
}

#[test]
fn a_long_disk_name_is_shortened() {
    let name = "è".repeat(MAX_NAME);
    let disk = Disk {
        id: DISK,
        name,
        bytes: 0,
        content: Content::Nothing,
    };
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = Reply::Disk(Some(disk)).encode(&mut data).unwrap();
    let Some(Reply::Disk(Some(disk))) = Reply::decode(kind, &data[..length]) else {
        panic!("un disco");
    };
    assert_eq!(disk.name, "è".repeat(MAX_NAME / 2));
}

#[test]
fn a_restored_folder_stays_where_it_belongs() {
    for name in ["2026-12-27 10.30", "Copia 3"] {
        assert!(is_valid_folder(name), "{name}");
    }
    let long = "a".repeat(MAX_FOLDER + 1);
    for name in [
        "",
        "..",
        ".nascosta",
        "a/b",
        "a\\b",
        "a.",
        "a ",
        " a",
        "è",
        &long,
    ] {
        assert!(!is_valid_folder(name), "{name}");
        let mut data = [0; MAX_LENGTH];
        for request in [
            Request::Restore(COPY, name),
            Request::RestoreItem(COPY, name, "lettera.txt"),
        ] {
            let (kind, length) = request.encode(&mut data).unwrap();
            assert_eq!(Request::decode(kind, &data[..length]), None);
        }
    }
}

#[test]
fn unknown_values_are_refused() {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = Reply::State(State::default()).encode(&mut data).unwrap();
    for index in [0, 1, 2, 4] {
        let mut wrong = data;
        wrong[index] = 9;
        assert_eq!(Reply::decode(kind, &wrong[..length]), None);
    }
    let (kind, length) = Request::RestoreItem(COPY, "Copia", "")
        .encode(&mut data)
        .unwrap();
    assert_eq!(Request::decode(kind, &data[..length]), None);
    assert_eq!(Request::decode(99, &[]), None);
    assert_eq!(Reply::decode(99, &[]), None);
}
