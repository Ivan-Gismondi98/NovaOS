//! `RustyVault`: `/programmi/sistema/rustyvault/programma`, avviato dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;
    use std::rc::Rc;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_vault::{System, Vault, options, random};

    let display = take_service(nova_display_client::SERVICE).and_then(Handle::from_raw);
    let door = Rc::new(Door(Channel(display.ok_or("nessuno schermo")?)));
    let mut vault = Vault::new(Box::new(System::new(door.clone())), random);
    nova_ui::run(&mut || door.open(), &options()?, &mut vault, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
