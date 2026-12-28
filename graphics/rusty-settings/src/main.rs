//! Impostazioni: `/programmi/sistema/impostazioni/programma`, avviata dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;
    use std::rc::Rc;

    use nova_display_client::Door;
    use nova_rt::ipc::{Channel, Handle};
    use rusty_settings::{Page, Settings, System};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let display = service(nova_display_client::SERVICE).ok_or("nessuno schermo")?;
    let door = Rc::new(Door(display));
    let system = System::new(service, door.clone());
    let mut settings = Settings::new(Box::new(system));
    // Chi le apre può indicare la pagina.
    let page = std::env::args().nth(1);
    if let Some(page) = page.as_deref().and_then(Page::from_name) {
        settings.open(page);
    }
    let options = rusty_settings::options()?;
    nova_ui::run(&mut || door.open(), &options, &mut settings, &mut |_| {})?;
    Ok(())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
