use nova_package::SecretKey;

use super::*;

struct Content(Vec<u8>);

impl Disk for Content {
    fn sectors(&self) -> u64 {
        (self.0.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        true
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let start = sector as usize * SECTOR;
        let source = self.0.get(start..start + target.len()).ok_or(DiskError)?;
        target.copy_from_slice(source);
        Ok(())
    }

    fn write(&mut self, _: u64, _: &[u8]) -> Result<(), DiskError> {
        Err(DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Err(DiskError)
    }
}

const FOLDERS: [&str; 3] = ["utenti", "programmi", "programmi/applicazioni"];

const OLD_START: &[u8] = &[9; 700];

fn key() -> PublicKey {
    SecretKey::new(&[7; 32]).public()
}

fn numbers(length: usize) -> Vec<u8> {
    (0..length).map(|index| (index * 7 % 251) as u8).collect()
}

fn medium(selector: &[u8], system: &[u8]) -> Content {
    let mut content = build(key(), &FOLDERS, [selector, OLD_START], system).unwrap();
    content.resize(content.len().next_multiple_of(SECTOR), 0);
    Content(content)
}

#[test]
fn everything_is_read_back() {
    let selector = numbers(MIB as usize + 700);
    let system = numbers(2 * MIB as usize + 333);
    let mut disk = medium(&selector, &system);
    let medium = Medium::read(&mut disk).unwrap();
    assert_eq!(
        (medium.key, &medium.folders[..]),
        (key(), &FOLDERS.map(String::from)[..])
    );
    assert!(medium.read_selector(&mut disk).unwrap() == selector);

    assert_eq!(medium.read_old_start(&mut disk).unwrap(), OLD_START);

    let mut reader = medium.open_system(&mut disk);
    let mut found = Vec::new();
    for length in [28, 100, MIB as usize, 5, MIB as usize, 200] {
        let mut part = vec![0; length];
        assert!(reader.fill(&mut part));
        found.extend(part);
    }
    assert!(found == system);
    assert!(!reader.fill(&mut [0]));
}

#[test]
fn damage_is_found() {
    let mut disk = medium(&numbers(3000), &numbers(3000));
    let medium = Medium::read(&mut disk).unwrap();
    disk.0[MIB as usize + 2999] ^= 1;
    let result = medium.read_selector(&mut disk);
    assert_eq!(result, Err(Error::Damaged));
    disk.0[2 * MIB as usize] ^= 1;
    let result = medium.read_old_start(&mut disk);
    assert_eq!(result, Err(Error::Damaged));
    for change in [0, 40, 200] {
        let mut disk = Content(disk.0.clone());
        disk.0[change] = 0xff;
        assert_eq!(Medium::read(&mut disk), Err(Error::Format));
    }
    let mut empty = Content(vec![0; MIB as usize]);
    assert_eq!(Medium::read(&mut empty), Err(Error::Format));
}

#[test]
fn wrong_folders_are_refused() {
    for folder in ["", "/", "a//b", "../a", "a/.", "a\nsistema = 3", "a\0b"] {
        assert_eq!(build(key(), &[folder], [&[1]; 2], &[1]), None, "{folder:?}");
    }
    assert_eq!(build(key(), &["cartella"; 1000], [&[1]; 2], &[1]), None);
}
