//! NOVA OS da usare: il sistema vero in una finestra di QEMU, con un disco che resta tra una volta e l'altra.

use std::fs;

use crate::architecture::Architecture;
use crate::cli::DesktopOptions;
use crate::desktop::Script;
use crate::{Error, disk, image, local_store, portable, scenario, std_library, vm, volume};

pub(crate) fn run(options: &DesktopOptions) -> Result<(), Error> {
    let scenario = if options.is_usb {
        &scenario::PORTABLE
    } else {
        &scenario::REAL
    };
    let image = image::create(scenario)?;
    let directory = image.with_extension("disco");
    if options.is_new && directory.exists() {
        fs::remove_dir_all(&directory)?;
    }
    if disk::path(&directory, 0).exists() {
        if options.is_updated {
            volume::update_desktop(
                &directory,
                &std_library::programs(Architecture::X86_64)?,
                Architecture::X86_64,
            )?;
        } else {
            println!(
                "Uso il disco della volta precedente, con i suoi programmi. Per aggiornarli: --update. Per ricominciare: --new"
            );
        }
    } else {
        // Un disco preparato solo in parte non deve sembrare pronto: si crea accanto e poi prende il suo posto.
        let partial = image.with_extension("parziale");
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        if options.is_usb {
            portable::prepare(
                &partial,
                &image,
                portable::DEFAULT_GIB,
                portable::Content::Complete,
            )?;
        } else {
            volume::create_desktop(
                &partial,
                &std_library::programs(Architecture::X86_64)?,
                Script::Real,
                Architecture::X86_64,
            )?;
        }
        if directory.exists() {
            fs::remove_dir_all(&directory)?;
        }
        fs::rename(partial, &directory)?;
    }
    let names = local_store::prepare(&directory)?;
    if names.is_empty() {
        println!(
            "L'archivio di RustyStore è vuoto: cargo nova craft wordcraft --test e cargo nova claude-code preparano le applicazioni."
        );
    } else {
        println!(
            "In RustyStore, solo da questo computer: {}",
            names.join(", ")
        );
    }
    println!("NOVA OS si apre in una finestra. Si chiude con Spegni, dal menu dell'utente.");
    vm::open(options, scenario, &image, &directory)
}
