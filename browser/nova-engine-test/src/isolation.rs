//! Un motore che si comporta male. Il programma finto è `browser/nova-fake-engine`.

use std::path::Path;
use std::time::Duration;

use nova_engine_client::{Broken, Command, Engine, Event, MEMORY, Place, Size, no_network};

const LONG: Duration = Duration::from_secs(60);
/// Breve: il motore finto non disegna nulla.
const LIMIT: Duration = Duration::from_secs(4);

fn start(root: &Path) -> Engine {
    let size = Size::new(300, 200).unwrap();
    let place = Place {
        root: root.into(),
        temporary: crate::TEMPORARY.into(),
        memory: MEMORY,
        limit: LIMIT,
    };
    let mut engine = Engine::start(&place, size, size, |replies| Ok(no_network(replies))).unwrap();
    assert_eq!(engine.next(LONG).unwrap(), Some(Event::Ready));
    engine
}

fn ask(engine: &mut Engine, task: &str) -> Result<Option<Event>, Broken> {
    engine.send(Command::Open(task.into())).unwrap();
    engine.next(LONG)
}

pub(crate) fn run(root: &Path) {
    let mut engine = start(root);
    let title = |text: &str| Some(Event::Title(text.into()));
    assert_eq!(ask(&mut engine, "isolamento").unwrap(), title("isolato"));
    println!("Motore isolato da file, rete e programmi");

    // Il principale e i 95 che si aggiungono: meno uno se il traduttore ne usa.
    let Some(Event::Title(count)) = ask(&mut engine, "thread").unwrap() else {
        panic!("risposta inattesa");
    };
    assert_eq!(count, "95");
    println!("Thread del motore: {count}");
    drop(engine);

    let mut engine = start(root);
    let size = Size::new(200, 100).unwrap();
    engine.send(Command::Resize(size)).unwrap();
    assert_eq!(
        ask(&mut engine, "immagine").unwrap(),
        Some(Event::Image(size))
    );
    let mut image = Vec::new();
    engine.take_image(size, &mut image).unwrap();
    assert_eq!(image.len(), size.length());
    let mut pixels = image.as_chunks::<4>().0.iter().zip(0_usize..);
    assert!(pixels.all(|(pixel, at)| *pixel == [at as u8, 1, 2, 255]));
    println!("Immagine ricevuta dalla memoria condivisa");

    // Ogni volta il browser prosegue e avvia un altro motore.
    for (task, is_expected) in [
        (
            "immagine-enorme",
            (|broken| matches!(broken, Broken::Format)) as fn(&Broken) -> bool,
        ),
        ("caso", |broken| matches!(broken, Broken::Format)),
        ("silenzio", |broken| matches!(broken, Broken::Silent)),
        ("interruzione", |broken| matches!(broken, Broken::Ended)),
        ("memoria", |broken| matches!(broken, Broken::Ended)),
    ] {
        let broken = ask(&mut engine, task).unwrap_err();
        assert!(is_expected(&broken), "{task}: {broken:?}");
        engine = start(root);
        println!("Motore riavviato dopo: {task}");
    }
    assert_eq!(ask(&mut engine, "isolamento").unwrap(), title("isolato"));
}
