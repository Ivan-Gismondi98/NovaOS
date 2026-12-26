//! Sessione che fa interrompere il servizio audio durante un suono di sistema. Quello che resta del suono si
//! perde, ma i successivi si sentono di nuovo.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    use std::os::nova::take_service;
    use std::thread;
    use std::time::{Duration, Instant};

    use nova_audio_client::{Audio, WHOLE};
    use nova_rt::ipc::{Channel, Handle};
    use nova_system_sounds_client::{Outcome, SystemSounds, Volume};

    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
    /// Lo stesso valore è in userland/nova-test-program, `faulty_audio.rs`: vanno cambiati insieme.
    const FAULT: u8 = 13;
    /// Dura cinque secondi.
    const LONG: &str = "alimentazione.avvio";
    const NEXT: &str = "rete.persa";

    let service = |name| {
        let handle = take_service(name).and_then(Handle::from_raw);
        Channel(handle.unwrap_or_else(|| panic!("servizio {name} assente")))
    };
    let audio = Audio(service(nova_audio_client::SERVICE));
    let sounds = SystemSounds(service(nova_system_sounds_client::SERVICE));
    let wait_until = |is_reached: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(60);
        while !is_reached() {
            assert!(Instant::now() < end, "attesa troppo lunga");
            thread::sleep(Duration::from_millis(50));
        }
    };

    // Il suono dell'avvio del sistema.
    wait_until(&|| !audio.status(WHOLE).unwrap().is_playing);
    assert_eq!(sounds.preview(LONG, TIMEOUT), Ok(Outcome::Played));
    wait_until(&|| audio.status(WHOLE).unwrap().is_playing);
    thread::sleep(Duration::from_millis(500));
    assert!(audio.status(WHOLE).unwrap().is_playing);
    let volume = Volume::new(FAULT, false).unwrap();
    audio.set_volume(WHOLE, volume).unwrap_err();
    println!("Servizio audio interrotto durante un suono");

    // Finché non riparte la risposta è solo che non c'è audio.
    let plays = || match sounds.play(NEXT, TIMEOUT).unwrap() {
        Outcome::Played => true,
        Outcome::Unavailable | Outcome::Limited => false,
        outcome => panic!("risposta inattesa: {outcome:?}"),
    };
    wait_until(&plays);
    // Lo stesso suono si ripete solo quando il primo è finito.
    wait_until(&plays);
    println!("Suoni ripresi dopo il riavvio dell'audio");
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}
