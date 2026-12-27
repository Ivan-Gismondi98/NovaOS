//! Crea `src/volume.bin`. Richiede Linux, i permessi di amministratore e i pacchetti `ntfs-3g` e `attr`:
//!
//! ```text
//! cargo run -p nova-ntfs-image --example crea -- <cartella vuota> tools/nova-ntfs-image/src/volume.bin
//! ```

use std::error::Error;
use std::fs::{self, File};
use std::os::unix::fs::{FileExt, symlink};
use std::path::Path;
use std::process::Command;

use nova_ntfs_image::{LENGTH, NAMES, TEXT, compressed, divided, large, pack};

/// Byte del programma di avvio, che NOVA OS non usa e non distribuisce.
const BOOT_PROGRAM: [std::ops::Range<usize>; 2] = [0..3, 84..510];

fn run(program: &str, arguments: &[&str]) -> Result<(), Box<dyn Error>> {
    let status = Command::new(program).args(arguments).status()?;
    if !status.success() {
        return Err(format!("{program} non riuscito").into());
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, directory, output] = &arguments[..] else {
        return Err("uso: crea <cartella vuota> <volume.bin>".into());
    };
    let image = format!("{directory}/volume.img");
    let mounted = format!("{directory}/montato");
    fs::create_dir(&mounted)?;
    File::create(&image)?.set_len(LENGTH as u64)?;
    let options = [
        "-F", "-q", "-Q", "-T", "-s", "512", "-c", "4096", "-p", "2048",
    ];
    run("mkntfs", &[&options[..], &["-L", "Prove", &image]].concat())?;
    run("ntfs-3g", &["-o", "compression", &image, &mounted])?;
    let filled = fill(Path::new(&mounted));
    run("umount", &[&mounted])?;
    filled?;

    let mut volume = fs::read(&image)?;
    // La copia finale del primo settore contiene lo stesso programma.
    for sector in [0, LENGTH - 512] {
        for range in BOOT_PROGRAM {
            volume[sector..][range].fill(0);
        }
    }
    empty_journal(&mut volume);
    let packed = pack(&volume);
    println!("{} byte", packed.len());
    fs::write(output, packed)?;
    Ok(())
}

fn fill(root: &Path) -> Result<(), Box<dyn Error>> {
    let trip = root.join("Vacanze al mare");
    fs::create_dir(&trip)?;
    fs::write(root.join("Relazione finale.txt"), TEXT)?;
    let large = large();
    fs::write(trip.join("foto.raw"), &large)?;

    // Due file scritti a turno si dividono in parti. Il secondo si toglie.
    let copy = File::create(trip.join("copia.raw"))?;
    let other = File::create(trip.join("altro"))?;
    for (index, part) in large.chunks(65536).enumerate() {
        let position = index as u64 * 65536;
        copy.write_all_at(part, position)?;
        copy.sync_all()?;
        other.write_all_at(&[1; 4096], index as u64 * 4096)?;
        other.sync_all()?;
    }
    drop(other);
    fs::remove_file(trip.join("altro"))?;

    let packed = root.join("Compressi");
    fs::create_dir(&packed)?;
    let path = packed.to_str().ok_or("percorso errato")?;
    // Attributo "compresso" di Windows: vale per i file creati nella cartella.
    run(
        "setfattr",
        &["-n", "system.ntfs_attrib_be", "-v", "0x00000810", path],
    )?;
    fs::write(packed.join("testo.txt"), compressed())?;

    let divided = divided();
    let file = File::create(root.join("diviso.raw"))?;
    file.set_len(divided.len() as u64)?;
    for (index, part) in divided.chunks(8192).enumerate() {
        file.write_all_at(&part[..4], index as u64 * 8192)?;
    }

    let names = root.join("Molti nomi");
    fs::create_dir(&names)?;
    let first = names.join("Nome numero 000.txt");
    fs::write(&first, TEXT)?;
    for index in 1..NAMES {
        fs::hard_link(&first, names.join(format!("Nome numero {index:03}.txt")))?;
    }

    let accented = root.join("Perché è così 日本 🎵.txt");
    fs::write(&accented, "")?;
    let path = accented.to_str().ok_or("percorso errato")?;
    run(
        "setfattr",
        &["-n", "system.ntfs_dos_name", "-v", "PERCH~1.TXT", path],
    )?;
    for name in ["Maiuscole", "MAIUSCOLE"] {
        fs::write(root.join(name), name)?;
    }
    // Più di 255 byte in UTF-8.
    fs::write(root.join("日".repeat(100)), "lungo")?;
    symlink("Relazione finale.txt", root.join("collegamento"))?;
    Ok(())
}

/// Toglie i blocchi pieni di 0xff, con cui si prepara il registro delle modifiche.
fn empty_journal(volume: &mut [u8]) {
    for block in volume.as_chunks_mut::<4096>().0 {
        if block.iter().all(|byte| *byte == 0xff) {
            block.fill(0);
        }
    }
}
