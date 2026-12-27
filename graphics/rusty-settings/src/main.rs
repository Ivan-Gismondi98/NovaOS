//! Impostazioni: `/programmi/sistema/impostazioni/programma`, avviata dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;
    use std::rc::Rc;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_settings::{Settings, System};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let door = Rc::new(Door(display));
    let system = System::new(
        service(nova_preferences_client::SERVICE),
        service(nova_app_client::SERVICE),
        service(nova_system_sounds_client::SERVICE),
        service(nova_identity_client::SERVICE),
        service(nova_permissions_client::SERVICE),
        service(nova_clock_client::SERVICE),
        service(nova_backup_control::SERVICE),
        door.clone(),
    );
    let mut settings = Settings::new(Box::new(system));
    let options = rusty_settings::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut settings, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
