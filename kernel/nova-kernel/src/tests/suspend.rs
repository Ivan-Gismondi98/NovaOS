//! Sospensione del computer: tools/nova-dev lo risveglia dopo qualche secondo.

use nova_abi::CallError;

use super::*;
use crate::device::Control;
use crate::suspend::suspend;

pub(super) fn check(info: &BootInfo<'_>) {
    /// Durata minima della sospensione, stabilita da tools/nova-dev.
    const ASLEEP: u64 = 3;
    let program = module(info, "programma");
    let processors = nova_hal::online_processors();

    // Con un dispositivo in uso non succede nulla.
    let [device, _] = generators();
    let Some(charge) = Account::new().charge() else {
        panic!("nessun posto");
    };
    let control = Control::open(&device, false, charge);
    let control = control.unwrap_or_else(|error| panic!("dispositivo occupato: {error:?}"));
    assert!(
        suspend() == Err(CallError::Busy),
        "sospeso con un dispositivo in uso"
    );
    drop(control);
    check_drivers(info);

    // Programmi al lavoro su ogni processore, e uno che attende.
    let busy: Vec<_> = (0..processors)
        .map(|_| spin(program, 1, Class::Interactive, UNLIMITED))
        .collect();
    let waiting = threads::spawn(Class::Interactive, Affinity::ANY, || sleep(4000));
    let waiting = waiting.unwrap_or_else(|error| panic!("thread: {error:?}"));
    sleep(200);
    for round in 0..2 {
        let free = settled_free_frames(program);
        let (now, date) = (time::now(), time::date());
        let result = suspend();
        assert!(result.is_ok(), "computer non sospeso: {result:?}");
        let elapsed = time::now() - now;
        let passed = time::date().zip(date).map(|(after, before)| after - before);
        // La data comprende il riposo, l'orologio no.
        let asleep = passed.map_or(0, |passed| passed / 1_000_000_000);
        println!("Data avanzata di {asleep} secondi, orologio di {elapsed:?}");
        assert!((ASLEEP..60).contains(&asleep), "data errata");
        assert!(elapsed < Duration::from_secs(ASLEEP), "orologio errato");
        assert!(
            nova_hal::online_processors() == processors,
            "processori fermi"
        );
        let used = || -> Vec<_> {
            busy.iter()
                .map(|process| process.processor_time())
                .collect()
        };
        let before = used();
        sleep(1000);
        for (before, after) in before.into_iter().zip(used()) {
            assert!(after > before, "un programma non è ripartito");
        }
        for processor in 0..processors {
            spawn(Class::Interactive, Affinity::only(processor), || sleep(10)).join();
        }
        if round > 0 {
            expect_free_frames(free);
        }
    }
    waiting.join();
    busy.iter().for_each(|process| end(process));
    drop(busy);
    // Driver, interrupt e isolamento della memoria funzionano come prima.
    check_drivers(info);
    println!("Sospensione provata");
}
