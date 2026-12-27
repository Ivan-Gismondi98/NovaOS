//! NOVA OS da usare: il sistema vero in una finestra di QEMU, con un disco che resta tra una volta e l'altra.

use std::fs;

use crate::cli::DesktopOptions;
use crate::desktop::Script;
use crate::{Error, disk, image, scenario, std_library, vm, volume};

pub(crate) fn run(options: &DesktopOptions) -> Result<(), Error> {
    let image = image::create(&scenario::REAL)?;
    let directory = image.with_extension("disco");
    if options.is_new && directory.exists() {
        fs::remove_dir_all(&directory)?;
    }
    if disk::path(&directory, 0).exists() {
        println!(
            "Uso il disco della volta precedente, con i suoi programmi. Per aggiornarli e ricominciare: --new"
        );
    } else {
        // Un disco preparato solo in parte non deve sembrare pronto: si crea accanto e poi prende il suo posto.
        let partial = image.with_extension("parziale");
        if partial.exists() {
            fs::remove_dir_all(&partial)?;
        }
        fs::create_dir_all(&partial)?;
        volume::create_desktop(&partial, &std_library::programs()?, Script::Real)?;
        if directory.exists() {
            fs::remove_dir_all(&directory)?;
        }
        fs::rename(partial, &directory)?;
    }
    println!("NOVA OS si apre in una finestra. Si chiude con Spegni, dal menu dell'utente.");
    vm::open(options, &image, &directory)
}
