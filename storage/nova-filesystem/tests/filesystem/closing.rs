//! Interruzioni in ogni momento della chiusura.

use crate::disk::{Event, Memory, check, check_recovery, linux_format, name};
use nova_vfs::{FileSystem, Kind};

#[test]
fn interrupted_closing_keeps_changes() {
    const CONTENT: &[u8] = b"Appunti";
    let mut data = linux_format(16 << 20);
    let disk = Memory::new(data.clone());
    let mut volume = disk.mount();
    let root = volume.root();
    for number in 0..4 {
        let directory = volume.create(root, name(&format!("cartella{number}")), Kind::Directory);
        let directory = directory.unwrap().node;
        for file in ["resta", "sparisce"] {
            let file = volume.create(directory, name(file), Kind::File).unwrap();
            volume.write(file.node, 0, CONTENT).unwrap();
        }
        volume.sync().unwrap();
        let removed = volume.remove(directory, name("sparisce")).unwrap();
        volume.release(removed.unwrap()).unwrap();
    }
    volume.sync().unwrap();
    let start = disk.0.events.borrow().len();
    volume.unmount().unwrap();

    let events = disk.0.events.borrow();
    assert!(events.len() > start);
    for (index, event) in events.iter().enumerate() {
        if index >= start {
            eprintln!("evento {index}, chiusura da {start} a {}", events.len());
            // Prima con gli strumenti di Linux, poi da soli.
            check_recovery(&data);
            let disk = Memory::new(data.clone());
            let mut volume = disk.mount();
            for number in 0..4 {
                let directory = volume.find(root, name(&format!("cartella{number}")));
                let directory = directory.unwrap().node;
                let file = volume.find(directory, name("resta")).unwrap();
                let mut content = [0; CONTENT.len()];
                assert_eq!(volume.read(file.node, 0, &mut content), Ok(content.len()));
                assert_eq!(content, CONTENT);
                assert!(volume.find(directory, name("sparisce")).is_err());
            }
            volume.unmount().unwrap();
            check(&disk.0.data.borrow());
        }
        if let Event::Write(start, source) = event {
            data[*start..*start + source.len()].copy_from_slice(source);
        }
    }
    check(&data);
}
