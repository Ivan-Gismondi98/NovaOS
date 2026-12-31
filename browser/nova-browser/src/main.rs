//! NOVA Browser: `/applicazione/programma` del suo pacchetto, avviato dal gestore delle applicazioni.
//!
//! Chiede il permesso di usare Internet e, per i siti che lo chiedono all'utente, quello di mostrare notifiche. I cookie li cifra con una chiave tenuta tra i segreti dell'utente. Il motore sta nella stessa cartella, e lo può avviare perché il pacchetto lo dichiara.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod place;

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;
    use std::rc::Rc;

    use nova_browser::{Browser, MINIMUM, SIZE, TITLE, engines_for, speakers, start};
    use nova_display_client::{Door, Size};
    use nova_rt::ipc::{Channel, Handle};

    let service = |name: &str| take_service(name).and_then(Handle::from_raw).map(Channel);
    let door = Rc::new(Door(
        service(nova_display_client::SERVICE).ok_or("nessuno schermo")?,
    ));
    let size = |(width, height)| Size::new(width, height).ok_or("dimensioni non valide");
    let options = nova_ui::Options {
        title: TITLE,
        size: size(SIZE)?,
        minimum: size(MINIMUM)?,
        portable: false,
    };
    // Senza il permesso manca, e il browser lo spiega quando serve.
    let network = service(nova_net_client::SERVICE).map(nova_net_client::Network);
    // Se manca, le pagine si vedono lo stesso.
    let speakers = speakers(service(nova_audio_client::SERVICE).map(nova_audio_client::Audio));
    // Quanta ne resta alla sessione, senza toglierla alle altre applicazioni: lo sa chi avvia il browser.
    let memory = std::env::args()
        .nth(1)
        .ok_or("memoria non indicata")?
        .parse()?;
    // Quelle di prima possono essere rimaste da una chiusura improvvisa.
    let folder = std::path::Path::new("/dati/motore");
    if folder.exists() {
        std::fs::remove_dir_all(folder)?;
    }
    let mut count = 0;
    let start = move |size, largest| {
        count += 1;
        start(
            network.as_ref(),
            speakers.clone(),
            memory,
            folder.join(count.to_string()),
            size,
            largest,
        )
    };
    let mut browser = Browser::new(Box::new(start))
        .with_choices("/dati/scelte.txt".into())
        .with_engines(engines_for(memory));
    // Senza i segreti dell'utente i cookie non vanno sul disco.
    if let Some(safe) = service(nova_secrets_client::SERVICE).and_then(place::safe) {
        browser = browser.with_cookies(safe);
    }
    let mut browser = browser
        .with_keeper(Box::new(place::Places::new(Rc::clone(&door))))
        .with_vault(Box::new(place::Passwords::new(Rc::clone(&door))));
    let result = nova_ui::run(&mut || door.open(), &options, &mut browser, &mut |_| {});
    browser.finish();
    Ok(result?)
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
