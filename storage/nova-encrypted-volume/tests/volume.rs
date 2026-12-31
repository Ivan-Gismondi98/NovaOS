//! Volumi creati qui e da `cryptsetup`, su Linux.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use nova_encrypted_volume::{
    self as luks, Cost, EncryptedDisk, Error, Header, LENGTH, Replaced, is_encrypted,
};
use nova_vfs::{Disk, DiskError, SECTOR};
use sha2::{Digest, Sha256};

const PHRASE: &[u8] = "tre cavalli bianchi e un pérò".as_bytes();
const RECOVERY: &[u8] = b"ABCD-EFGH-1234-5678";
/// Il minimo, per non rallentare le prove.
const COST: Cost = Cost {
    memory: 64,
    passes: 1,
};
const MEMORY: u32 = 1 << 20;
const SIZE: usize = LENGTH as usize + (2 << 20);

#[derive(Clone)]
struct Memory {
    data: Vec<u8>,
    /// Scritture ancora possibili: poi il computer si spegne.
    writes: usize,
}

impl Memory {
    fn new(data: Vec<u8>) -> Self {
        Self {
            data,
            writes: usize::MAX,
        }
    }
}

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.data.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        let data = self.data.get(sector as usize * SECTOR..).ok_or(DiskError)?;
        target.copy_from_slice(data.get(..target.len()).ok_or(DiskError)?);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.writes = self.writes.checked_sub(1).ok_or(DiskError)?;
        let start = sector as usize * SECTOR;
        let place = self.data.get_mut(start..start + source.len());
        place.ok_or(DiskError)?.copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

/// Imprevedibile quanto basta per una prova che si possa ripetere.
fn noise(seed: u64) -> impl FnMut(&mut [u8]) -> Result<(), DiskError> {
    let mut state = seed | 1;
    move |target| {
        for byte in target {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *byte = (state >> 32) as u8;
        }
        Ok(())
    }
}

fn pattern(length: usize) -> Vec<u8> {
    let mut data = vec![0; length];
    noise(99)(&mut data).unwrap();
    data
}

fn made() -> Memory {
    let mut disk = Memory::new(pattern(SIZE));
    luks::format(&mut disk, &[PHRASE, RECOVERY], COST, noise(1)).unwrap();
    disk
}

fn open(mut disk: Memory, secret: &[u8]) -> Result<EncryptedDisk<Memory>, Error> {
    let header = Header::read(&mut disk)?;
    let key = header.unlock(&mut disk, secret, MEMORY)?;
    EncryptedDisk::new(disk, &header, &key)
}

fn error<T>(result: Result<T, Error>) -> Error {
    result.err().unwrap()
}

fn content(disk: &mut impl Disk) -> Vec<u8> {
    let mut data = vec![0; disk.sectors() as usize * SECTOR];
    disk.read(0, &mut data).unwrap();
    data
}

#[test]
fn every_secret_opens_the_same_data() {
    let mut disk = made();
    assert!(is_encrypted(&mut disk).unwrap());
    let mut volume = open(disk.clone(), PHRASE).unwrap();
    assert_eq!(volume.sectors(), 4096);
    let data = pattern(2 << 20);
    volume.write(0, &data).unwrap();
    assert_eq!(content(&mut volume), data);
    assert_eq!(
        error(open(disk.clone(), b"tre cavalli")),
        Error::WrongSecret
    );

    let written = volume.into_inner();
    let mut other = open(written, RECOVERY).unwrap();
    assert!(content(&mut other) == data);
}

/// `cryptsetup` ha aperto proprio questi byte: se cambiano, vanno ripetute con lui le ultime prove.
#[test]
fn the_format_does_not_change_by_mistake() {
    let mut volume = open(made(), PHRASE).unwrap();
    volume.write(0, &pattern(2 << 20)).unwrap();
    let written = volume.into_inner().data;
    let hash = Sha256::digest(&written);
    let hash: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        hash,
        "381f9c70a095d434dd2098111fa3b5fbb72692cd08410ee2404065f83d82820e"
    );
}

#[test]
fn equal_sectors_do_not_look_alike() {
    let folder = Folder::new("somiglianze");
    let path = folder.0.join("disco");
    let mut volume = open_file(&path, &made(), PHRASE);
    volume.write(0, &vec![7; 2 << 20]).unwrap();
    let raw = fs::read(&path).unwrap();
    let mut blocks: Vec<_> = raw[LENGTH as usize..].chunks(16).collect();
    let count = blocks.len();
    blocks.sort_unstable();
    blocks.dedup();
    assert_eq!(blocks.len(), count);
}

#[test]
fn small_reads_and_writes_agree_with_whole_ones() {
    let mut volume = open(made(), PHRASE).unwrap();
    let mut data = content(&mut volume);
    let mut random = noise(5);
    for turn in 0..300_u32 {
        let mut place = [0; 3];
        random(&mut place).unwrap();
        let sector = usize::from(place[0]) * 15 + usize::from(place[1] % 8);
        let count = usize::from(place[2]) % 200 + 1;
        let count = count.min(4096 - sector);
        let range = sector * SECTOR..(sector + count) * SECTOR;
        if turn % 2 == 0 {
            random(&mut data[range.clone()]).unwrap();
            volume.write(sector as u64, &data[range]).unwrap();
        } else {
            let mut read = vec![0; count * SECTOR];
            volume.read(sector as u64, &mut read).unwrap();
            assert!(read == data[range]);
        }
    }
    assert!(content(&mut volume) == data);
    // Oltre la fine, e parti di un settore.
    assert!(volume.read(4096, &mut [0; SECTOR]).is_err());
    assert!(volume.write(4095, &[0; 2 * SECTOR]).is_err());
    assert!(volume.write(u64::MAX, &[0; SECTOR]).is_err());
    assert!(volume.read(0, &mut [0; 100]).is_err());
}

#[test]
fn one_header_is_enough() {
    let whole = made();
    for (place, is_second) in [(0, false), (100, false), (5000, false), (16 << 10, true)] {
        let mut disk = whole.clone();
        disk.data[place] ^= 1;
        let mut header = Header::read(&mut disk).unwrap();
        assert!(header.needs_repair());
        header.unlock(&mut disk, PHRASE, MEMORY).unwrap();
        header.repair(&mut disk, noise(3)).unwrap();
        assert!(!header.needs_repair());
        assert!(!Header::read(&mut disk).unwrap().needs_repair());
        // Ora l'altra copia si può perdere.
        let other = if is_second { 0 } else { 16 << 10 };
        disk.data[other..][..4096].fill(0);
        let header = Header::read(&mut disk).unwrap();
        header.unlock(&mut disk, RECOVERY, MEMORY).unwrap();
    }
    let mut disk = whole.clone();
    disk.data[5000] ^= 1;
    disk.data[(16 << 10) + 5000] ^= 1;
    assert_eq!(error(Header::read(&mut disk)), Error::Damaged);
    assert_eq!(
        error(Header::read(&mut Memory::new(vec![0; SIZE]))),
        Error::NotEncrypted
    );
    assert_eq!(
        error(Header::read(&mut Memory::new(Vec::new()))),
        Error::NotEncrypted
    );
}

/// Altrimenti chi ripara un filesystem scriverebbe sopra ai dati.
#[test]
fn a_volume_without_the_first_header_is_still_encrypted() {
    let mut disk = made();
    disk.write(0, &[0; 4096]).unwrap();
    assert!(is_encrypted(&mut disk).unwrap());
    // Un filesystem creato dopo, che non arriva a coprire la seconda.
    let mut sector = [0; SECTOR];
    sector[56..58].copy_from_slice(&[0x53, 0xef]);
    disk.write(2, &sector).unwrap();
    assert!(!is_encrypted(&mut disk).unwrap());
}

#[test]
fn a_changed_key_is_noticed() {
    // Ogni parte di una chiave conta, dalla prima all'ultima. L'altra non ne risente.
    for place in [32 << 10, (32 << 10) + 150_000, (32 << 10) + 255_999] {
        let mut disk = made();
        disk.data[place] ^= 1;
        assert_eq!(error(open(disk.clone(), PHRASE)), Error::WrongSecret);
        open(disk, RECOVERY).unwrap();
    }
}

#[test]
fn an_interrupted_creation_leaves_no_volume() {
    let mut writes = 0;
    loop {
        // Al posto di un altro volume cifrato: le sue chiavi non devono tornare.
        let mut disk = made();
        disk.writes = writes;
        let result = luks::format(&mut disk, &[b"nuova"], COST, noise(8));
        if result.is_ok() {
            break;
        }
        assert_eq!(error(result), Error::Device);
        disk.writes = usize::MAX;
        match Header::read(&mut disk) {
            // Non ha scritto ancora nulla.
            Ok(header) if writes == 0 => assert!(!header.needs_repair()),
            // La seconda copia si scrive quando le chiavi ci sono già.
            Ok(header) => {
                assert!(header.needs_repair());
                assert!(open(disk.clone(), b"nuova").is_ok());
                assert_eq!(error(open(disk, PHRASE)), Error::WrongSecret);
            }
            Err(error) => assert_eq!(error, Error::NotEncrypted),
        }
        writes += 1;
    }
    assert!(writes > 16);
}

const NEW: &[u8] = b"sette gatti sul tetto";

fn replace(disk: &mut Memory, current: &[u8], replaced: Replaced) -> Result<(), Error> {
    let mut header = Header::read(disk)?;
    let key = header.replace(disk, current, NEW, replaced, COST.memory, noise(7))?;
    assert!(header.accepts(&key)?);
    Ok(())
}

#[test]
fn a_secret_changes_and_the_data_does_not() {
    for (current, replaced, valid, lost) in [
        (PHRASE, Replaced::Same, RECOVERY, PHRASE),
        (RECOVERY, Replaced::Same, PHRASE, RECOVERY),
        (RECOVERY, Replaced::Others, RECOVERY, PHRASE),
        (PHRASE, Replaced::Others, PHRASE, RECOVERY),
    ] {
        let mut disk = made();
        let before = content(&mut open(disk.clone(), PHRASE).unwrap());
        let old = disk.clone();
        replace(&mut disk, current, replaced).unwrap();
        for secret in [valid, NEW] {
            assert_eq!(content(&mut open(disk.clone(), secret).unwrap()), before);
        }
        assert_eq!(error(open(disk.clone(), lost)), Error::WrongSecret);
        assert!(!Header::read(&mut disk).unwrap().needs_repair());
        // Chi rimette l'intestazione di prima non riapre il volume con il segreto tolto.
        disk.data[..32 << 10].copy_from_slice(&old.data[..32 << 10]);
        assert_eq!(error(open(disk, lost)), Error::WrongSecret);
    }
}

#[test]
fn many_changes_find_room_for_the_next_one() {
    let mut disk = made();
    let mut current = PHRASE.to_vec();
    for round in 0..70_u32 {
        let new = format!("frase numero {round}").into_bytes();
        let mut header = Header::read(&mut disk).unwrap();
        let seed = u64::from(round) + 100;
        let result = header.replace(
            &mut disk,
            &current,
            &new,
            Replaced::Same,
            COST.memory,
            noise(seed),
        );
        result.unwrap();
        current = new;
    }
    assert!(open(disk.clone(), &current).is_ok());
    assert!(open(disk, RECOVERY).is_ok());
}

#[test]
fn an_interrupted_change_never_locks_the_volume() {
    let made = made();
    for replaced in [Replaced::Same, Replaced::Others] {
        for writes in 0.. {
            let mut disk = made.clone();
            disk.writes = writes;
            let result = replace(&mut disk, PHRASE, replaced);
            disk.writes = usize::MAX;
            let opens = |secret| open(disk.clone(), secret).is_ok();
            let kept = if replaced == Replaced::Same {
                RECOVERY
            } else {
                PHRASE
            };
            assert!(opens(kept), "{writes}");
            let lost = if replaced == Replaced::Same {
                PHRASE
            } else {
                RECOVERY
            };
            assert!(opens(lost) || opens(NEW), "{writes}");
            if result.is_ok() {
                assert!(opens(NEW) && !opens(lost));
                assert!(writes >= 4);
                break;
            }
        }
    }
}

#[test]
fn a_refused_change_writes_nothing() {
    let made = made();
    let mut disk = made.clone();
    assert_eq!(
        replace(&mut disk, b"sbagliata", Replaced::Same),
        Err(Error::WrongSecret)
    );
    let mut header = Header::read(&mut disk).unwrap();
    let empty = header.replace(
        &mut disk,
        PHRASE,
        b"",
        Replaced::Same,
        COST.memory,
        noise(7),
    );
    assert_eq!(error(empty), Error::Unsupported);
    assert!(disk.data == made.data);
}

#[test]
fn impossible_requests_are_refused() {
    let mut small = Memory::new(vec![0; LENGTH as usize]);
    let result = luks::format(&mut small, &[PHRASE], COST, noise(1));
    assert_eq!(error(result), Error::TooSmall);
    let mut disk = Memory::new(vec![1; SIZE]);
    for secrets in [&[][..], &[&b""[..]], &[PHRASE; 33]] {
        let result = luks::format(&mut disk, secrets, COST, noise(1));
        assert_eq!(error(result), Error::Unsupported);
    }
    assert!(disk.data.iter().all(|byte| *byte == 1));

    let mut disk = made();
    let header = Header::read(&mut disk).unwrap();
    let result = header.unlock(&mut disk, PHRASE, 63);
    assert_eq!(error(result), Error::Memory);
}

/// Cartella che sparisce con la prova.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("nova-luks-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Un file usato come disco.
struct FileDisk(fs::File);

impl Disk for FileDisk {
    fn sectors(&self) -> u64 {
        self.0.metadata().unwrap().len() / SECTOR as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        use std::os::unix::fs::FileExt;
        let place = sector * SECTOR as u64;
        self.0.read_exact_at(target, place).map_err(|_| DiskError)
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        use std::os::unix::fs::FileExt;
        let place = sector * SECTOR as u64;
        self.0.write_all_at(source, place).map_err(|_| DiskError)
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

fn open_file(path: &Path, disk: &Memory, secret: &[u8]) -> EncryptedDisk<FileDisk> {
    fs::write(path, &disk.data).unwrap();
    open_path(path, secret)
}

fn open_path(path: &Path, secret: &[u8]) -> EncryptedDisk<FileDisk> {
    let file = fs::File::options().read(true).write(true).open(path);
    let mut disk = FileDisk(file.unwrap());
    let header = Header::read(&mut disk).unwrap();
    assert!(!header.needs_repair());
    let key = header.unlock(&mut disk, secret, MEMORY).unwrap();
    EncryptedDisk::new(disk, &header, &key).unwrap()
}

/// `None` se `cryptsetup` non è installato: serve solo a queste prove.
fn cryptsetup(folder: &Folder, secret: &[u8], arguments: &[&str]) -> Option<Output> {
    let key = folder.0.join("frase");
    fs::write(&key, secret).unwrap();
    let mut command = Command::new("cryptsetup");
    command.arg("--batch-mode").arg("--key-file").arg(key);
    command.args(arguments).output().ok()
}

#[test]
fn linux_opens_what_we_create() {
    let folder = Folder::new("nostri");
    let path = folder.0.join("disco");
    let name = path.to_str().unwrap();
    let data = pattern(2 << 20);
    open_file(&path, &made(), PHRASE).write(0, &data).unwrap();
    for secret in [PHRASE, RECOVERY, b"sbagliata"] {
        let arguments = ["open", "--test-passphrase", name];
        let Some(output) = cryptsetup(&folder, secret, &arguments) else {
            println!("cryptsetup non è installato: prova saltata");
            return;
        };
        assert_eq!(
            output.status.success(),
            secret != b"sbagliata",
            "{output:?}"
        );
    }
    let mut changed = Memory::new(fs::read(&path).unwrap());
    replace(&mut changed, RECOVERY, Replaced::Others).unwrap();
    let other = folder.0.join("cambiato");
    fs::write(&other, &changed.data).unwrap();
    for (secret, is_valid) in [(PHRASE, false), (RECOVERY, true), (NEW, true)] {
        let arguments = ["open", "--test-passphrase", other.to_str().unwrap()];
        let output = cryptsetup(&folder, secret, &arguments).unwrap();
        assert_eq!(output.status.success(), is_valid, "{output:?}");
    }
    // Toglie la cifratura da tutto il volume.
    let header = folder.0.join("intestazione");
    let header = header.to_str().unwrap();
    let arguments = [
        "reencrypt",
        "--decrypt",
        "--force-offline-reencrypt",
        "--header",
        header,
        name,
    ];
    let output = cryptsetup(&folder, PHRASE, &arguments).unwrap();
    assert!(output.status.success(), "{output:?}");
    let plain = fs::read(&path).unwrap();
    assert!(plain[..data.len()] == data);
}

#[test]
fn volumes_of_linux_open() {
    let data = pattern(1 << 20);
    for (index, (block, derivation)) in [
        ("512", "argon2id"),
        ("4096", "argon2id"),
        ("4096", "argon2i"),
        ("1024", "pbkdf2"),
    ]
    .into_iter()
    .enumerate()
    {
        let folder = Folder::new(&format!("di-linux-{index}"));
        let path = folder.0.join("disco");
        // In chiaro, con lo spazio in fondo per l'intestazione.
        let mut plain = data.clone();
        plain.resize(data.len() + (32 << 20), 0);
        fs::write(&path, &plain).unwrap();
        let name = path.to_str().unwrap();
        let mut arguments = vec![
            "reencrypt",
            "--encrypt",
            "--force-offline-reencrypt",
            "--type=luks2",
            "--reduce-device-size=32M",
            "--sector-size",
            block,
            "--pbkdf",
            derivation,
        ];
        if derivation == "pbkdf2" {
            arguments.push("--pbkdf-force-iterations=1000");
        } else {
            arguments.extend(["--pbkdf-force-iterations=4", "--pbkdf-memory=64"]);
            arguments.push("--pbkdf-parallel=2");
        }
        arguments.push(name);
        let Some(output) = cryptsetup(&folder, PHRASE, &arguments) else {
            println!("cryptsetup non è installato: prova saltata");
            return;
        };
        assert!(output.status.success(), "{output:?}");
        let mut volume = open_path(&path, PHRASE);
        assert_eq!(volume.block(), block.parse::<u32>().unwrap() / 512);
        let mut read = vec![0; data.len()];
        volume.read(0, &mut read).unwrap();
        assert!(read == data);

        // Una scrittura più piccola di un gruppo non tocca ciò che le sta intorno.
        volume.write(13, &[3; 3 * SECTOR]).unwrap();
        let mut changed = data.clone();
        changed[13 * SECTOR..16 * SECTOR].fill(3);
        open_path(&path, PHRASE).read(0, &mut read).unwrap();
        assert!(read == changed);
    }
}
