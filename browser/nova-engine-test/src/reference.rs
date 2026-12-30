//! Le stesse pagine su Linux: serve a preparare l'immagine attesa, e a provare il motore senza avviare NOVA OS.

use std::path::Path;
use std::time::Duration;
use std::{env, fs};

use nova_engine_client::{Broken, Command, Event, Local, Size, no_network};

use crate::pages::{Motor, check};

const LIMIT: Duration = Duration::from_secs(60);

impl Motor for Local {
    fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.send(command)
    }

    fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken> {
        self.next(timeout)
    }

    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        self.take_image(size, target)
    }
}

pub(crate) fn run() {
    let mut arguments = env::args_os().skip(1);
    let (Some(program), Some(image)) = (arguments.next(), arguments.next()) else {
        panic!("uso: nova-engine-test <motore> <immagine>");
    };
    let size = Size::new(640, 480).unwrap();
    let mut motor = Local::start(Path::new(&program), "Europe/Rome", size, |replies| {
        Ok(no_network(replies))
    })
    .unwrap();
    // Al primo avvio il motore consegna anche i programmi con cui disegna, da conservare.
    let first = loop {
        match motor.next(LIMIT).unwrap() {
            Some(Event::Programs(_)) => {}
            event => break event,
        }
    };
    assert_eq!(first, Some(Event::Ready));
    let seen = check(motor);
    println!("Prima pagina in {:?}", seen.first);
    fs::write(image, seen.image).unwrap();
}
