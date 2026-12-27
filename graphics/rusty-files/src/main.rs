//! RustyFiles: `/programmi/sistema/rustyfiles/programma`, avviato dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_files::{Files, System};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let system = System::new(service(nova_external_disks::SERVICE));
    let mut files = Files::new("/documenti".into(), Box::new(system));
    let door = Door(display);
    let options = rusty_files::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut files, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
