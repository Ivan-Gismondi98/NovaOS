//! RustyPhotos: `/programmi/sistema/rustyphotos/programma`, avviato dal gestore delle applicazioni.
//!
//! Vede una sola cartella, `/immagini`, senza poterla cambiare. L'argomento è il nome dell'immagine da mostrare.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::env;
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_photos::{Photos, options};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let door = Door(service(nova_display_client::SERVICE).ok_or("nessuno schermo")?);
    let name = env::args().nth(1);
    let mut photos = Photos::new("/immagini".into(), name.as_deref());
    nova_ui::run(&mut || door.open(), &options()?, &mut photos, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
