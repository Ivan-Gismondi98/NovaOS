//! Scrivania di chi usa il computer: `/programmi/scrivania`, avviata dal gestore delle applicazioni.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;
    use std::time::Duration;

    use nova_app_client::Applications;
    use nova_display_client::Door;
    use nova_identity_client::{Identity, Reply, Request, Role};
    use nova_rt::ipc::{Channel, Handle};
    use nova_system_sounds_client::{SERVICE, SystemSounds};

    let service = |name: &str| {
        let channel = take_service(name).and_then(Handle::from_raw).map(Channel);
        channel.ok_or_else(|| format!("servizio {name} assente"))
    };
    let identity = Identity(service("identita")?);
    let user = match identity.ask(&Request::WhoAmI, Some(Duration::from_secs(30))) {
        Ok((Reply::User(user), _)) => user,
        other => return Err(format!("utente sconosciuto: {other:?}").into()),
    };
    let options = nova_desktop::Options {
        user: &user.name,
        can_lock: user.role != Role::Guest,
        portable: false,
        sounds: service(SERVICE).ok().map(SystemSounds),
        vpn: service(nova_vpn_client::SERVICE)
            .ok()
            .map(nova_vpn_client::Door),
        wifi: service(nova_wifi_client::SERVICE)
            .ok()
            .map(nova_wifi_client::Door),
        cards: service(nova_device_access_client::SERVICE)
            .ok()
            .map(nova_device_access_client::Cards),
        // La scelta di un ospite finisce con la sua sessione: non gli si chiede nulla.
        search: service(nova_update_search_control::SERVICE)
            .ok()
            .filter(|_| user.role != Role::Guest)
            .map(nova_update_search_control::Search),
        changed: &mut |_| {},
    };
    let applications = Applications::new(service(nova_app_client::SERVICE)?);
    let end = nova_desktop::run(
        Door(service(nova_display_client::SERVICE)?),
        applications,
        service(nova_preferences_client::SERVICE)
            .ok()
            .map(nova_preferences_client::Door),
        options,
    )?;
    // Lo legge la sessione.
    std::process::exit(end.code() as i32)
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
