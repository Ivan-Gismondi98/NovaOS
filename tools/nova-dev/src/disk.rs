//! Dischi dello scenario `disco`: contenuto iniziale e controllo di ciò che la prova ha scritto.

use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use crate::Error;
use crate::check::wait_for;
use crate::qmp::{self, Qmp};

pub(crate) const COUNT: u32 = 2;

// Gli stessi valori sono in userland/nova-test-program, `disks.rs`: vanno cambiati insieme.
const SECTOR: usize = 512;
const SECTORS: u64 = 16384;
/// Settore del primo disco che non si riesce a leggere.
const UNREADABLE: u64 = 1000;
/// Settori del primo disco riscritti dalla prova.
const WRITTEN: std::ops::Range<u64> = 100..164;
const ORIGINAL: u8 = 1;
const REWRITTEN: u8 = 2;
/// Durata del rallentamento.
const SLOW: Duration = Duration::from_secs(10);

fn content(sector: u64, seed: u8) -> [u8; SECTOR] {
    let mut data = std::array::from_fn(|index| (sector as usize * 31 + index * 7) as u8 ^ seed);
    data[..8].copy_from_slice(&sector.to_le_bytes());
    data
}

pub(crate) fn path(directory: &Path, index: u32) -> PathBuf {
    directory.join(format!("disco{index}.img"))
}

/// Opzioni di QEMU per aprire il disco. `path` ha già le virgole raddoppiate. Il
/// secondo è in sola lettura, se il controller lo permette.
pub(crate) fn source(index: u32, path: &str, can_protect: bool) -> String {
    let name = format!("driver=raw,node-name=disco{index}");
    if index == 0 {
        format!(
            "{name},file.driver=blkdebug,file.image.driver=file,file.image.filename={path},\
             file.inject-error.0.event=none,file.inject-error.0.iotype=read,\
             file.inject-error.0.sector={UNREADABLE}"
        )
    } else {
        let protection = if can_protect { ",read-only=on" } else { "" };
        format!("{name}{protection},file.driver=file,file.filename={path}")
    }
}

pub(crate) fn create(directory: &Path) -> Result<(), Error> {
    let data: Vec<u8> = (0..SECTORS)
        .flat_map(|sector| content(sector, ORIGINAL))
        .collect();
    for index in 0..COUNT {
        fs::write(path(directory, index), &data)?;
    }
    Ok(())
}

/// Ferma quasi del tutto il primo disco per qualche secondo, quando la prova lo chiede.
pub(crate) fn slow_down(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    limit_speed(
        "/machine/peripheral/unita0/virtio-backend",
        directory,
        log,
        end,
    )
}

/// Come [`slow_down`], per un disco NVMe.
pub(crate) fn slow_down_nvme(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    limit_speed("/machine/peripheral/unita0", directory, log, end)
}

/// Come [`slow_down`], per un disco SATA.
pub(crate) fn slow_down_sata(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    limit_speed("/machine/peripheral/unita0", directory, log, end)
}

fn limit_speed(device: &str, directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "Disco da rallentare", end)?;
    let mut qmp = Qmp::connect(&qmp::path(directory))?;
    set_speed(&mut qmp, device, 1)?;
    thread::sleep(SLOW);
    set_speed(&mut qmp, device, 0)
}

/// Limita i byte al secondo di un disco; zero toglie il limite.
pub(crate) fn set_speed(qmp: &mut Qmp, device: &str, bytes: u32) -> Result<(), Error> {
    qmp.ask(&format!(
        r#"{{"execute":"block_set_io_throttle","arguments":{{"id":"{device}","bps":{bytes},"bps_rd":0,"bps_wr":0,"iops":0,"iops_rd":0,"iops_wr":0}}}}"#
    ))?;
    Ok(())
}

/// Controlla ogni settore, anche quelli che la prova non doveva toccare.
pub(crate) fn check(directory: &Path) -> Result<(), Error> {
    for index in 0..COUNT {
        let data = fs::read(path(directory, index))?;
        if data.len() as u64 != SECTORS * SECTOR as u64 {
            return Err(format!("il disco {index} ha cambiato dimensione").into());
        }
        for (sector, found) in (0..).zip(data.as_chunks::<SECTOR>().0) {
            let written = index == 0 && WRITTEN.contains(&sector);
            let seed = if written { REWRITTEN } else { ORIGINAL };
            if *found != content(sector, seed) {
                return Err(format!(
                    "disco {index}: contenuto inatteso nel settore {sector}{}",
                    if written { ", da riscrivere" } else { "" }
                )
                .into());
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::FileExt;
    use std::{env, process};

    use super::*;

    #[test]
    fn missing_and_misplaced_writes_are_found() {
        let directory = env::temp_dir().join(format!("nova-disk-{}", process::id()));
        fs::create_dir(&directory).unwrap();
        create(&directory).unwrap();
        let file = fs::File::options()
            .write(true)
            .open(path(&directory, 0))
            .unwrap();
        let write = |sector: u64, data: [u8; SECTOR]| {
            file.write_all_at(&data, sector * SECTOR as u64).unwrap();
            check(&directory).is_ok()
        };

        let results: Vec<_> = WRITTEN
            .map(|sector| write(sector, content(sector, REWRITTEN)))
            .collect();
        let misplaced = write(WRITTEN.end, content(WRITTEN.end, REWRITTEN));
        fs::remove_dir_all(&directory).unwrap();
        // Il controllo riesce solo dopo l'ultima scrittura prevista.
        assert_eq!(results.iter().position(|ok| *ok), Some(results.len() - 1));
        assert!(!misplaced);
    }
}
