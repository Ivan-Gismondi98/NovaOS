//! RustySecurity: `/programmi/sistema/rustysecurity/programma`, avviato dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_security::{Security, System};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let door = Door(service(nova_display_client::SERVICE).ok_or("nessuno schermo")?);
    let mut security = Security::new(Box::new(System::new(service)));
    let options = rusty_security::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut security, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
