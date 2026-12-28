//! Programma avviato come sessione, che prova le autorizzazioni permanenti delle schede e la loro revoca. Le schede si
//! collegano da `tools/nova-dev`, `known_cards.rs`. Vanno cambiati insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
mod cards;

#[cfg(target_os = "nova")]
fn main() {
    match std::env::args().next().as_deref() {
        Some("accesso") => cards::log_in(),
        _ => program::run(),
    }
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::fs::File;
    use std::io::{Seek, SeekFrom, Write};
    use std::mem::ManuallyDrop;
    use std::os::nova::{attach_folder, detach_folder, take_service};
    use std::path::Path;
    use std::sync::mpsc::{Receiver, channel};
    use std::thread::{self, sleep};
    use std::time::{Duration, Instant};

    use nova_device_access_client::{Card, Error, Failure, MAX_CLIENTS, State};
    use nova_external_disks::ExternalDisks;
    use nova_identity_client::Request;
    use nova_rt::ipc::{Channel, Handle, wait};

    use crate::cards::{Desk, model};

    const NETWORK: u16 = 0x10d3;
    /// Scheda che l'elenco contiene ma che non è collegata.
    const ABSENT: u64 = 7;
    const FOLDER: &str = "/esterno";
    const PART: usize = 64 << 10;
    const PARTS: usize = 32;
    /// Tempo concesso ai dischi di una scheda revocata, con un margine.
    const LIMIT: Duration = Duration::from_secs(14);
    /// Tempo perché il disco rallenti.
    const PAUSE: Duration = Duration::from_secs(2);

    fn refused<T>(failure: Failure) -> Result<T, Error> {
        Err(Error::Refused(failure))
    }

    fn find(desk: &Desk, id: u32) -> Card {
        let mut cards = desk.list().into_iter();
        cards.find(|card| card.id == id).expect("scheda assente")
    }

    fn ticket(desk: &Desk) -> [u8; 16] {
        desk.ticket(&Request::AuthorizeDevice)
    }

    /// Attende la prossima scheda di questo modello.
    fn next(desk: &Desk, last: &mut u32, wanted: u16) -> Card {
        loop {
            let mut cards = desk.list().into_iter();
            if let Some(card) = cards.find(|card| card.id > *last && model(card) == wanted) {
                *last = card.id;
                return card;
            }
            desk.wait();
        }
    }

    /// Toglie l'autorizzazione e attende che la scheda sia ferma.
    fn revoke(desk: &Desk, id: u32) {
        desk.cards.revoke(ticket(desk), id).unwrap();
        loop {
            // Una sola lettura: tra due la scheda potrebbe essersi fermata.
            let state = desk.state(id);
            if state == Some(State::Refused) {
                break;
            }
            assert_eq!(state, Some(State::Closing));
            desk.wait();
        }
        assert!(!find(desk, id).is_known);
    }

    /// Schede presenti all'avvio: quella di rete è nell'elenco, le altre no.
    fn check_initial(desk: &Desk) -> u32 {
        let cards = desk.list();
        let find = |wanted: &dyn Fn(&Card) -> bool| {
            let mut cards = cards.iter();
            *cards.find(|card| wanted(card)).expect("scheda assente")
        };
        assert_eq!(cards.len(), 3);
        let system = find(&|card| card.is_system);
        assert_eq!(system.state, State::Allowed);
        assert_eq!(
            desk.cards.revoke(ticket(desk), system.id),
            refused(Failure::System)
        );
        let other = find(&|card| card.state == State::Waiting);
        assert!(!other.has_serial && !other.is_known);
        assert_eq!(
            desk.cards.allow(ticket(desk), other.id, true),
            refused(Failure::NoSerial)
        );
        assert_eq!(
            desk.cards.revoke(ticket(desk), other.id),
            refused(Failure::State)
        );
        let network = find(&|card| model(card) == NETWORK);
        assert_eq!(network.state, State::Allowed);
        assert!(network.has_serial && network.is_known);
        println!("Schede presenti all'avvio riconosciute");
        network.id
    }

    fn check_list(desk: &Desk, network: u32) {
        let cards = &desk.cards;
        let first = cards.known(0).unwrap().unwrap();
        assert_eq!(first.functions, find(desk, network).functions);
        assert_eq!(cards.known(1).unwrap().unwrap().serial, ABSENT);
        assert_eq!(cards.known(2), Ok(None));
        assert_eq!(cards.forget([1; 16], ABSENT), refused(Failure::Denied));
        cards.forget(ticket(desk), ABSENT).unwrap();
        assert_eq!(
            cards.forget(ticket(desk), ABSENT),
            refused(Failure::NotFound)
        );
        // Una scheda collegata si revoca, altrimenti continuerebbe a funzionare.
        assert_eq!(
            cards.forget(ticket(desk), first.serial),
            refused(Failure::State)
        );
        assert_eq!(cards.known(1), Ok(None));

        assert_eq!(cards.revoke([1; 16], network), refused(Failure::Denied));
        assert_eq!(cards.stop(network), refused(Failure::State));
        assert_eq!(desk.state(network), Some(State::Allowed));
        revoke(desk, network);
        assert_eq!(cards.known(0), Ok(None));
        println!("Scheda revocata");
        cards.allow(ticket(desk), network, true).unwrap();
        assert!(find(desk, network).is_known);
        assert_eq!(cards.known(0).unwrap().unwrap().serial, first.serial);
        println!("Scheda autorizzata sempre");
    }

    fn open_disk(disks: &ExternalDisks) {
        let news = disks.watch().unwrap();
        let volume = loop {
            if let Some(volume) = disks.volume(0).unwrap() {
                break volume;
            }
            wait(&[&news.0], Some(LIMIT)).unwrap();
        };
        // Il canale passa alla libreria.
        let folder = ManuallyDrop::new(disks.open_to_change(&volume.id).unwrap());
        attach_folder(FOLDER, folder.0.raw()).unwrap();
    }

    /// Scrive più volte lo stesso contenuto finché il disco si può usare. Il canale riceve il numero di parti scritte
    /// per intero, quando sono permanenti.
    fn copy() -> (thread::JoinHandle<()>, Receiver<usize>) {
        let (sender, receiver) = channel();
        let copy = thread::spawn(move || {
            let write = || {
                let mut file = File::create(Path::new(FOLDER).join("copia.bin"))?;
                for count in 0.. {
                    let part = count % PARTS;
                    if part == 0 {
                        file.seek(SeekFrom::Start(0))?;
                    }
                    file.write_all(&vec![part as u8 + 1; PART])?;
                    file.sync_data()?;
                    let _ = sender.send(count + 1);
                }
                Ok::<_, std::io::Error>(())
            };
            println!(
                "Copia interrotta: {:?}",
                write().map_err(|error| error.kind())
            );
        });
        (copy, receiver)
    }

    /// Revoca un disco mentre vi si scrive, prima normale e poi troppo lento.
    fn check_disk(desk: &Desk, disks: &ExternalDisks, disk: &Card) {
        assert!(!disk.has_serial);
        desk.cards.allow(ticket(desk), disk.id, false).unwrap();
        open_disk(disks);
        let (writer, written) = copy();
        // Tutto il file, poi una parte qualsiasi.
        while written.recv().unwrap() <= PARTS {}
        let started = Instant::now();
        revoke(desk, disk.id);
        println!("Disco chiuso in {} ms", started.elapsed().as_millis());
        writer.join().unwrap();
        detach_folder(FOLDER).unwrap();
        assert_eq!(disks.volume(0).unwrap(), None);

        // Autorizzata di nuovo, il suo disco torna disponibile.
        desk.cards.allow(ticket(desk), disk.id, false).unwrap();
        open_disk(disks);
        let (writer, written) = copy();
        written.recv().unwrap();
        println!("Disco da rallentare");
        sleep(PAUSE);
        desk.cards.revoke(ticket(desk), disk.id).unwrap();
        assert_eq!(desk.cards.stop(disk.id), refused(Failure::State));
        let started = Instant::now();
        while desk.state(disk.id) == Some(State::Closing) {
            assert!(started.elapsed() < LIMIT);
            desk.wait();
        }
        assert_eq!(desk.state(disk.id), Some(State::Stuck));
        println!("Disco che non finisce di chiudersi");
        desk.cards.stop(disk.id).unwrap();
        while desk.state(disk.id) != Some(State::Refused) {
            desk.wait();
        }
        println!("Scheda fermata");
        writer.join().unwrap();
        detach_folder(FOLDER).unwrap();
    }

    /// Revoca un controller USB mentre la sua chiavetta è in uso.
    fn check_stick(desk: &Desk, disks: &ExternalDisks, controller: &Card) {
        desk.cards
            .allow(ticket(desk), controller.id, false)
            .unwrap();
        println!("Controller autorizzato");
        open_disk(disks);
        let (writer, written) = copy();
        written.recv().unwrap();
        revoke(desk, controller.id);
        writer.join().unwrap();
        detach_folder(FOLDER).unwrap();
        assert_eq!(disks.volume(0).unwrap(), None);
        println!("Chiavetta chiusa");
    }

    /// Un altro ingresso vede lo stesso elenco e riceve i propri avvisi. I posti sono limitati, e si liberano.
    fn check_share(desk: &Desk, id: u32) {
        let mut others: Vec<_> = (1..MAX_CLIENTS)
            .map(|_| desk.cards.share().unwrap())
            .collect();
        assert_eq!(
            desk.cards.share().err(),
            Some(Error::Refused(Failure::Limit))
        );
        let other = others.pop().unwrap();
        let news = other.watch().unwrap();
        drop(others);
        desk.cards.refuse(id).unwrap();
        wait(&[&news.0], Some(LIMIT)).unwrap();
        desk.wait();
        let mut cards = (0..).map_while(|index| other.card(index).unwrap());
        assert!(cards.any(|card| card.id == id && card.state == State::Refused));
        // Il sistema si accorge dei canali chiusi al controllo successivo.
        other.share().unwrap();
        println!("Ingressi condivisi");
    }

    pub(crate) fn run() {
        let desk = Desk::open().expect("schede assenti");
        let network = check_initial(&desk);
        check_list(&desk, network);

        // Tolta e ricollegata, funziona senza chiedere niente.
        let mut last = desk.list().iter().map(|card| card.id).max().unwrap();
        let card = next(&desk, &mut last, NETWORK);
        assert_eq!(card.state, State::Allowed);
        assert!(card.is_known);
        println!("Scheda ricollegata riconosciuta");
        // Un'altra dello stesso modello, nello stesso alloggiamento.
        let card = next(&desk, &mut last, NETWORK);
        assert_eq!(card.state, State::Waiting);
        assert!(card.has_serial && !card.is_known);
        println!("Scheda diversa in attesa");
        check_share(&desk, card.id);

        let disk = next(&desk, &mut last, 0x10);
        let channel = take_service(nova_external_disks::SERVICE).and_then(Handle::from_raw);
        let disks = ExternalDisks(Channel(channel.expect("dischi esterni assenti")));
        check_disk(&desk, &disks, &disk);
        let controller = next(&desk, &mut last, 0x0d);
        check_stick(&desk, &disks, &controller);
        println!("Schede ricordate provate");
    }
}
