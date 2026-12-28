//! RustyFiles: `/programmi/sistema/rustyfiles/programma`, avviato dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use nova_system_sounds_client::{Notifier, SystemSounds};
    use rusty_files::{Files, System};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let system = System::new(
        service(nova_external_disks::SERVICE),
        service(nova_app_client::SERVICE),
    );
    let mut files = Files::new("/documenti".into(), Box::new(system));
    // Il Cestino si apre anche dal dock.
    if std::env::args().nth(1).as_deref() == Some(nova_app_protocol::TRASH) {
        files.open_trash();
    }
    if let Some(sounds) = service(nova_system_sounds_client::SERVICE) {
        let mut notifier = Notifier::new(SystemSounds(sounds));
        files = files.with_sounds(move |event| notifier.play(event));
    }
    let door = Door(display);
    let options = rusty_files::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut files, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
