//! Prova delle copie di sicurezza su NOVA OS.
//!
//! Usa soltanto `std` e `nova-backup`. Lascia in `/dati/copie` un archivio, che `tools/nova-dev` apre poi su
//! Linux con la stessa chiave di recupero.

#![forbid(unsafe_code)]

use std::error::Error;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::SystemTime;

use nova_backup::{Archive, Check, Existing, RecoveryKey, Source};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const NOTE: &str = "/dati/origine/nota.txt";
const LARGE: &str = "/dati/origine/immagini/grande";
const ARCHIVE: &str = "/dati/copie";
const RESTORED: &str = "/dati/ripristinati";

fn main() -> ExitCode {
    match run() {
        Ok(()) => {
            println!("Copie provate");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!("Prova non riuscita: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Numeri prevedibili, che vanno bene solo per una prova: così la chiave è nota anche a `tools/nova-dev`.
fn numbers() -> impl FnMut(&mut [u8]) -> std::io::Result<()> {
    let mut next = 1_u64;
    move |bytes| {
        for byte in bytes {
            next = next
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            *byte = (next >> 33) as u8;
        }
        Ok(())
    }
}

fn run() -> Result {
    fs::create_dir_all("/dati/origine/immagini")?;
    fs::write(NOTE, "Latte e pane\n")?;
    let large: Vec<u8> = (0..5 << 19).map(|index| (index / 7 % 251) as u8).collect();
    fs::write(LARGE, &large)?;

    let mut random = numbers();
    let recovery = RecoveryKey::generate(&mut random)?;
    let mut archive = Archive::create(Path::new(ARCHIVE), &recovery, &mut random)?;
    let source = Source {
        name: "origine",
        path: Path::new("/dati/origine"),
    };
    let time = || SystemTime::UNIX_EPOCH.elapsed().map(|time| time.as_secs());
    let first = archive.back_up(&[source], time()?, &mut random)?;
    assert_eq!((first.totals.files, first.totals.skipped), (2, 0));
    fs::write(NOTE, "Latte, pane e uova\n")?;
    let second = archive.back_up(&[source], time()?, &mut random)?;
    assert!(second.added < 4096, "copiato anche ciò che c'era già");
    println!("Copie eseguite: {}", archive.copies()?.len());

    // Riaperto come da un altro programma.
    let mut archive = Archive::open(Path::new(ARCHIVE), &recovery)?;
    let found = archive.check()?;
    assert!(found.blocks > 0);
    let expected = Check {
        blocks: found.blocks,
        ..Check::default()
    };
    assert_eq!(found, expected);
    let target = Path::new(RESTORED);
    let restored = archive.restore(first.id, None, target, Existing::Keep)?;
    assert_eq!(restored.files, 2);
    let note = target.join("origine/nota.txt");
    assert_eq!(fs::read_to_string(&note)?, "Latte e pane\n");
    assert_eq!(fs::read(target.join("origine/immagini/grande"))?, large);
    let path = Some("origine/nota.txt");
    let kept = archive.restore(second.id, path, target, Existing::Keep)?;
    assert_eq!((kept.files, kept.kept.len()), (0, 1));
    archive.restore(second.id, path, target, Existing::Replace)?;
    assert_eq!(fs::read_to_string(&note)?, "Latte, pane e uova\n");
    fs::remove_dir_all(RESTORED)?;

    archive.remove(first.id)?;
    assert!(archive.clean()? > 0);
    println!("Copie ripristinate");
    Ok(())
}
