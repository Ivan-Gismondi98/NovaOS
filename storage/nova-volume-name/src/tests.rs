extern crate std;

use std::ops::Range;
use std::path::PathBuf;
use std::process::{self, Command};
use std::string::ToString;
use std::vec::Vec;
use std::{env, format, fs, vec};

use nova_exfat_image::Options;
use nova_vfs::SECTOR;

use super::*;

const LIMIT: usize = 96;

fn read(data: &[u8]) -> String {
    let mut sectors = 0;
    let name = volume_name((data.len() / SECTOR) as u64, LIMIT, |sector, target| {
        let start = sector as usize * SECTOR;
        sectors += (target.len() / SECTOR) as u64;
        target.copy_from_slice(&data[start..start + target.len()]);
        Ok::<_, ()>(())
    });
    assert!(sectors <= MAX_SECTORS);
    assert!(name.len() <= LIMIT);
    name
}

/// Disco creato da un programma di Linux.
fn made_by(program: &str, options: &[&str], length: usize) -> Vec<u8> {
    let name = format!("nova-nome-{}-{program}-{}", process::id(), options.len());
    let path: PathBuf = env::temp_dir().join(name);
    fs::write(&path, vec![0; length]).unwrap();
    let output = Command::new(program).args(options).arg(&path).output();
    let output = output.expect("un programma per creare i dischi non è installato");
    let data = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{program}: {text}");
    data
}

fn exfat() -> Vec<u8> {
    let options = Options {
        length: 4 << 20,
        sector: 512,
        cluster: 4096,
        serial: 1,
    };
    nova_exfat_image::build(options, &[]).unwrap()
}

/// Scrive un valore dove si trova l'unica copia di un altro.
fn replace(data: &mut [u8], old: &[u8], new: &[u8]) -> Range<usize> {
    let mut places = data.windows(old.len()).enumerate();
    let place = places.find(|(_, part)| *part == old).unwrap().0;
    data[place..place + new.len()].copy_from_slice(new);
    place..place + new.len()
}

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn names_of_every_format_are_read() {
    let ext4 = made_by("mkfs.ext4", &["-q", "-L", "Copie di àèì"], 8 << 20);
    assert_eq!(read(&ext4), "Copie di àèì");
    let full = made_by(
        "mkfs.ext4",
        &["-q", "-F", "-L", "0123456789abcdef"],
        8 << 20,
    );
    assert_eq!(read(&full), "0123456789abcdef");
    for width in ["12", "16", "32"] {
        let length = if width == "12" { 2 << 20 } else { 40 << 20 };
        let fat = made_by("mkfs.fat", &["-F", width, "-n", "LE MIE FOTO"], length);
        assert_eq!(read(&fat), "LE MIE FOTO");
    }
    assert_eq!(read(&exfat()), "PROVA");
    let mut ntfs = nova_ntfs_image::build().unwrap();
    let name = read(&ntfs);
    assert!(!name.is_empty());
    let new: String = name.chars().map(|_| 'è').collect();
    replace(&mut ntfs, &wide(&name), &wide(&new));
    assert_eq!(read(&ntfs), new);
}

#[test]
fn volumes_without_a_name_are_accepted() {
    for data in [
        made_by("mkfs.ext4", &["-q"], 8 << 20),
        made_by("mkfs.fat", &[], 2 << 20),
        vec![0; 1 << 20],
        vec![0xff; 1 << 20],
        vec![0; SECTOR],
        Vec::new(),
    ] {
        assert_eq!(read(&data), "");
    }
}

#[test]
fn names_cannot_change_the_text_around() {
    assert_eq!(clean("  Foto \0\n", LIMIT), "Foto");
    assert_eq!(clean("a\u{202e}gpj.exe\u{2066}", LIMIT), "agpj.exe");
    assert_eq!(clean("日本語", 8), "日本");
    assert_eq!(clean("ab  cd", 4), "ab");
    let mut data = exfat();
    replace(&mut data, &wide("PROVA"), &wide("\u{202e}\u{7}OVA"));
    assert_eq!(read(&data), "OVA");
}

/// Una cartella principale che si ripete all'infinito e un disco che dà errore non fermano la ricerca.
#[test]
fn damaged_disks_are_abandoned() {
    let mut fat = made_by("mkfs.fat", &["-F", "32", "-s", "1", "-n", "X"], 40 << 20);
    let start = usize::from(u16::from_le_bytes([fat[14], fat[15]])) * SECTOR;
    // Il primo blocco della cartella precede sé stesso, e nessuno contiene il nome.
    fat[start + 8..start + 12].copy_from_slice(&2_u32.to_le_bytes());
    let mut name = b"X          \x08".to_vec();
    let place = replace(&mut fat, &name.clone(), &name);
    name[11] = 0;
    for entry in fat[place.start..place.start + SECTOR]
        .as_chunks_mut::<32>()
        .0
    {
        entry[..12].copy_from_slice(&name);
    }
    assert_eq!(read(&fat), "");
    let failing = volume_name(1 << 20, LIMIT, |_, _| Err(()));
    assert_eq!(failing, "".to_string());
}
