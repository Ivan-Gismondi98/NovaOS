//! Le stesse pagine su Linux: serve a preparare l'immagine attesa, e a provare il motore senza avviare NOVA OS.

use std::env;
use std::fs::{self, File};
use std::os::unix::fs::FileExt;
use std::process::{Child, Command as Process, Stdio};
use std::time::Duration;

use nova_engine_client::{Broken, Command, Event, Link, Size};

use crate::pages::{Motor, check};

const LIMIT: Duration = Duration::from_secs(60);

struct Local {
    process: Child,
    link: Link,
    memory: File,
}

impl Motor for Local {
    fn send(&mut self, command: Command) -> Result<(), Broken> {
        self.link.send(command)
    }

    fn next(&mut self, timeout: Duration) -> Result<Option<Event>, Broken> {
        self.link.next(timeout)
    }

    fn take_image(&mut self, size: Size, target: &mut Vec<u8>) -> Result<(), Broken> {
        target.resize(size.length(), 0);
        self.memory
            .read_exact_at(target, 0)
            .map_err(Broken::Stream)?;
        self.send(Command::Taken)
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

pub(crate) fn run() {
    let mut arguments = env::args_os().skip(1);
    let (Some(program), Some(image)) = (arguments.next(), arguments.next()) else {
        panic!("uso: nova-engine-test <motore> <immagine>");
    };
    let path = env::temp_dir().join(format!("nova-motore-{}", std::process::id()));
    fs::write(&path, "").unwrap();
    let mut process = Process::new(program)
        .arg(&path)
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .env("EGL_PLATFORM", "surfaceless")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let (input, output) = (process.stdin.take(), process.stdout.take());
    let mut motor = Local {
        link: Link::new(output.unwrap(), input.unwrap(), LIMIT).unwrap(),
        process,
        memory: File::open(&path).unwrap(),
    };
    let size = Size::new(640, 480).unwrap();
    motor.send(Command::Resize(size)).unwrap();
    assert_eq!(motor.next(LIMIT).unwrap(), Some(Event::Ready));
    // Da qui resta aperto solo per i due programmi.
    fs::remove_file(&path).unwrap();
    let seen = check(motor);
    println!("Prima pagina in {:?}", seen.first);
    fs::write(image, seen.image).unwrap();
}
