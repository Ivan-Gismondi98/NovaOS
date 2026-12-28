//! RustyDisks: `/programmi/sistema/rustydisks/programma`, avviato dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_disks::{Repair, System, protocol};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let system = System::new(
        service(nova_external_disks::SERVICE),
        service(protocol::SERVICE),
    );
    let mut repair = Repair::new(Box::new(system));
    let door = Door(display);
    let options = rusty_disks::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut repair, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
