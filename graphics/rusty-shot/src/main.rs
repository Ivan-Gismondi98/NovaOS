//! RustyShot: `/programmi/sistema/rustyshot/programma`, avviato dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;
    use std::rc::Rc;

    use nova_display_client::{Display, Door};
    use nova_rt::ipc::{Channel, Handle};
    use rusty_shot::{Shot, System};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let door = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let door = Rc::new(Door(door));
    // Prima di aprire la finestra, che altrimenti comparirebbe nell'immagine. Con un canale proprio: sull'altro la
    // finestra riceve l'aspetto scelto dall'utente.
    let display = door.open().map(Display);
    let pictures = rusty_shot::capture(&display.map_err(|error| format!("schermo: {error:?}"))?);
    let places = Box::new(System::new(door.clone()));
    let mut shot = Shot::new(pictures, "/immagini".into(), places);
    let options = rusty_shot::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut shot, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
