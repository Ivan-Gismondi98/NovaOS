//! Misura quanto costano una frase e la cifratura: `cargo run --release --example velocita`.

use std::time::Instant;

use nova_encrypted_volume::{Cost, EncryptedDisk, Error, Header, LENGTH, format};
use nova_vfs::{Disk, DiskError, SECTOR};

struct Memory(Vec<u8>);

impl Disk for Memory {
    fn sectors(&self) -> u64 {
        (self.0.len() / SECTOR) as u64
    }

    fn is_read_only(&self) -> bool {
        false
    }

    fn read(&mut self, sector: u64, target: &mut [u8]) -> Result<(), DiskError> {
        target.copy_from_slice(&self.0[sector as usize * SECTOR..][..target.len()]);
        Ok(())
    }

    fn write(&mut self, sector: u64, source: &[u8]) -> Result<(), DiskError> {
        self.0[sector as usize * SECTOR..][..source.len()].copy_from_slice(source);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), DiskError> {
        Ok(())
    }
}

fn main() -> Result<(), Error> {
    const MIB: usize = 1 << 20;
    const DATA: usize = 256 * MIB;
    let mut disk = Memory(vec![0; LENGTH as usize + DATA]);
    for (memory, passes) in [(64, 3), (128, 3), (256, 3), (256, 4), (512, 3)] {
        let cost = Cost {
            memory: memory << 10,
            passes,
        };
        format(&mut disk, &[b"una frase"], cost, |data| {
            data.fill(4);
            Ok(())
        })?;
        let header = Header::read(&mut disk)?;
        let start = Instant::now();
        header.unlock(&mut disk, b"una frase", cost.memory)?;
        println!("{memory} MiB, {passes} passaggi: {:?}", start.elapsed());
    }
    let header = Header::read(&mut disk)?;
    let key = header.unlock(&mut disk, b"una frase", u32::MAX)?;
    let mut volume = EncryptedDisk::new(disk, &header, &key)?;
    let mut data = vec![1; DATA];
    let speed = |start: Instant| (DATA / MIB) as f64 / start.elapsed().as_secs_f64();
    let start = Instant::now();
    volume.write(0, &data)?;
    println!("Scrittura: {:.0} MiB/s", speed(start));
    let start = Instant::now();
    volume.read(0, &mut data)?;
    println!("Lettura: {:.0} MiB/s", speed(start));
    Ok(())
}
