//! Usa le finestre della macchina virtuale con mouse, sola tastiera e schermo tattile, e controlla che
//! cosa cambia sullo schermo.
//!
//! Le finestre sono di `userland/nova-windows-test`, `interaction.rs`, che scrive ciò che riceve. Le immagini
//! attese vengono da `graphics/nova-compositor/examples/interazione.rs`. Vanno cambiati insieme.

use std::fmt::Write as _;
use std::mem;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, thread};

use crate::check::{POLL_INTERVAL, wait_count, wait_for};
use crate::input::{MAXIMUM, axis, button, key, send, send_to, touch};
use crate::network;
use crate::qmp::{self, Qmp};
use crate::screen::{CARD, Screenshot, Size, Viewer, path, save, screenshot, trace};
use crate::usb::unplug;
use crate::windows::{Expected, SCREEN};
use crate::{Error, external, suspension, volume};

/// Tempo concesso al sistema per mostrare l'effetto di un'azione.
pub(crate) const LIMIT: Duration = Duration::from_secs(10);
/// Tempo concesso a un lavoro che dipende dal disco e dalla velocità del computer.
const WORK_LIMIT: Duration = Duration::from_secs(120);
/// Un programma di altri, che in emulazione prepara da sé come disegnare.
const CHANGE_LIMIT: Duration = Duration::from_secs(180);
/// Un messaggio può arrivare solo dopo un riavvio.
const BOOT_LIMIT: Duration = Duration::from_secs(30);
/// Più dell'attesa prima di ripetere un tasto.
const HOLD: Duration = Duration::from_millis(700);

/// QEMU unisce le azioni che il mouse USB non ha ancora inviato: un pulsante premuto e il movimento successivo
/// arriverebbero insieme. Della tastiera conserva solo 16 codici.
const USB_PAUSE: Duration = Duration::from_millis(50);

/// Tempo tra due movimenti delle dita, come su uno schermo vero.
const STEP: Duration = Duration::from_millis(20);

/// Punti di un cursore del testo, al massimo.
const CARET: usize = 100;

const OVERVIEW: &str = "Operazione non ancora disponibile: Panoramica delle finestre";

/// Disegna le immagini attese, prima che la macchina virtuale parta.
pub(crate) fn prepare(directory: &Path) -> Result<(), Error> {
    let path = directory.to_str().ok_or("percorso temporaneo non valido")?;
    volume::reference_windows("interazione", &["run", "--", path])
}

/// Dove compare il puntatore.
const CENTER: (i64, i64) = (SCREEN.0 as i64 / 2, SCREEN.1 as i64 / 2);

/// Chi usa la macchina virtuale.
pub(crate) struct User<'a> {
    /// Nome dello scenario, per le schermate conservate.
    scenario: &'a str,
    directory: &'a Path,
    log: &'a Path,
    end: Instant,
    pub(crate) qmp: Qmp,
    viewer: Viewer,
    /// Posizione del puntatore.
    pointer: (i64, i64),
    /// Tempo dopo ogni azione della tastiera o del mouse.
    pause: Duration,
    /// Percentuale scelta nelle Impostazioni, vedere [`Self::set_speed`].
    speed: i64,
    /// Attesa per la prossima schermata.
    patience: Duration,
    /// Sospensioni del computer finora.
    suspensions: usize,
    /// L'ultima schermata riconosciuta.
    last: Option<Screenshot>,
}

impl<'a> User<'a> {
    pub(crate) fn connect(
        scenario: &'a str,
        directory: &'a Path,
        log: &'a Path,
        end: Instant,
    ) -> Result<Self, Error> {
        Ok(Self {
            scenario,
            directory,
            log,
            end,
            qmp: Qmp::connect(&qmp::path(directory))?,
            viewer: Viewer::connect(&path(directory, 0))?,
            pointer: CENTER,
            pause: Duration::ZERO,
            speed: 100,
            patience: LIMIT,
            suspensions: 0,
            last: None,
        })
    }

    /// La prossima schermata arriva solo alla fine di un lavoro lungo.
    pub(crate) fn expect_work(&mut self) {
        self.patience = WORK_LIMIT;
    }

    /// Fino a quando attendere la prossima schermata.
    pub(crate) fn next_limit(&mut self) -> Instant {
        self.end
            .min(Instant::now() + mem::replace(&mut self.patience, LIMIT))
    }

    /// Attende che il computer si sospenda e lo risveglia.
    pub(crate) fn wake(&mut self) -> Result<(), Error> {
        self.suspensions += 1;
        let end = self.end.min(Instant::now() + BOOT_LIMIT);
        suspension::wake(&mut self.qmp, self.log, self.suspensions, end)
    }

    /// Collega o scollega il cavo della scheda di rete.
    pub(crate) fn set_cable(&mut self, is_connected: bool) -> Result<(), Error> {
        Ok(network::set_cable(
            &mut self.qmp,
            network::CARD,
            is_connected,
        )?)
    }

    /// File in cui conservare una schermata.
    pub(crate) fn output(&self, name: &str) -> PathBuf {
        let file = format!("nova-{}-{name}.ppm", self.scenario);
        self.log.with_file_name(file)
    }

    pub(crate) fn limit(&self) -> Instant {
        self.end.min(Instant::now() + LIMIT)
    }

    pub(crate) fn wait(&self, message: &str) -> Result<(), Error> {
        wait_for(self.log, message, self.limit())
    }

    /// Attende che un messaggio sia comparso `count` volte.
    pub(crate) fn wait_count(&self, message: &str, count: usize) -> Result<(), Error> {
        let end = self.end.min(Instant::now() + BOOT_LIMIT);
        wait_count(self.log, message, count, end)
    }

    /// Come [`Self::wait`], fino alla fine del tempo della prova.
    pub(crate) fn wait_patiently(&self, message: &str) -> Result<(), Error> {
        wait_for(self.log, message, self.end)
    }

    /// Attende un messaggio che può comparire anche prima di un altro, dopo il quale lo si aspetta.
    pub(crate) fn wait_after(&self, first: &str, message: &str) -> Result<(), Error> {
        self.wait(first)?;
        let end = self.limit();
        loop {
            let output = fs::read(self.log)?;
            let output = String::from_utf8_lossy(&output);
            if output
                .split_once(first)
                .is_some_and(|(_, rest)| rest.contains(message))
            {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(format!("manca \"{message}\" dopo \"{first}\"").into());
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    /// Attende che lo schermo sia uguale a un'immagine attesa.
    pub(crate) fn see(&mut self, name: &str) -> Result<(), Error> {
        self.see_one_of(&[name]).map(drop)
    }

    /// Come [`Self::see`], sul secondo schermo.
    pub(crate) fn see_second(&mut self, name: &str, size: Size) -> Result<(), Error> {
        self.see_on(1, size, &[name]).map(drop)
    }

    /// Attende che lo schermo sia uguale a una delle immagini attese, e ne restituisce il nome.
    pub(crate) fn see_one_of<'b>(&mut self, names: &[&'b str]) -> Result<&'b str, Error> {
        self.see_on(0, SCREEN, names)
    }

    fn see_on<'b>(&mut self, head: usize, size: Size, names: &[&'b str]) -> Result<&'b str, Error> {
        let mut expected = Vec::new();
        for name in names {
            expected.push((*name, Expected::read(self.directory, name)?));
        }
        let end = self.limit();
        loop {
            let found = screenshot(&mut self.qmp, self.directory, head)?;
            let mut errors = String::new();
            let mut seen = None;
            for (name, expected) in &expected {
                match expected.compare_size(&found, size) {
                    Ok(()) => seen = Some(*name),
                    Err(error) => write!(errors, " schermata \"{name}\": {error}.")?,
                }
            }
            if seen.is_some() || Instant::now() >= end {
                let name = seen.unwrap_or("errata");
                save(&found, &self.output(name))?;
                return seen.ok_or_else(|| errors.trim_start().into());
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    /// Il primo schermo com'è ora, senza il puntatore.
    pub(crate) fn photo(&mut self) -> Result<Screenshot, Error> {
        screenshot(&mut self.qmp, self.directory, 0)
    }

    pub(crate) fn snap(&mut self, name: &str) -> Result<(), Error> {
        let photo = self.photo()?;
        save(&photo, &self.output(name))?;
        self.last = Some(photo);
        Ok(())
    }

    pub(crate) fn remember(&mut self, photo: Screenshot) {
        self.last = Some(photo);
    }

    /// Attende che almeno `points` punti siano diversi dall'ultima schermata riconosciuta e
    /// che per due secondi non cambi più nulla. Poi la conserva.
    pub(crate) fn see_change(&mut self, name: &str, points: usize) -> Result<(), Error> {
        self.change(name, points, Duration::from_secs(2))
    }

    /// Come `see_change`, per ciò che non si ferma, come un film.
    pub(crate) fn see_motion(&mut self, name: &str, points: usize) -> Result<(), Error> {
        self.change(name, points, Duration::ZERO)
    }

    fn change(&mut self, name: &str, points: usize, still: Duration) -> Result<(), Error> {
        let end = self.end.min(Instant::now() + CHANGE_LIMIT);
        let before = self.last.take().ok_or("nessuna schermata precedente")?;
        let mut found = self.photo()?;
        let mut since = Instant::now();
        loop {
            let changed = found.changed_points(&before);
            if changed >= points && since.elapsed() >= still {
                save(&found, &self.output(name))?;
                self.last = Some(found);
                return Ok(());
            }
            if Instant::now() >= end {
                save(&found, &self.output("errata"))?;
                return Err(format!("{changed} punti cambiati, attesi {points}").into());
            }
            thread::sleep(POLL_INTERVAL);
            let photo = self.photo()?;
            // Il cursore del testo lampeggia.
            if photo.changed_points(&found) > CARET {
                since = Instant::now();
            }
            found = photo;
        }
    }

    /// Attende che gli schermi siano spenti: QEMU non mostra più l'immagine del sistema.
    pub(crate) fn see_dark(&mut self) -> Result<(), Error> {
        let end = self.limit();
        while !self.photo()?.is_dark() {
            if Instant::now() >= end {
                return Err("lo schermo non si è spento".into());
            }
            thread::sleep(self.pause);
        }
        Ok(())
    }

    /// Attende che sul primo schermo ci sia una finestra, e che abbia finito di comparire.
    pub(crate) fn see_window(&mut self) -> Result<(), Error> {
        let end = self.limit();
        let mut previous = None;
        loop {
            let photo = self.photo()?;
            if photo.has_window() && previous.as_ref() == Some(&photo) {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err("nessuna finestra".into());
            }
            previous = Some(photo);
            thread::sleep(self.pause);
        }
    }

    /// Attende un puntatore con la forma indicata.
    fn see_cursor(&mut self, name: &str) -> Result<(), Error> {
        let expected = fs::read(self.directory.join(format!("{name}.rgba")))?;
        let (spot, pixels) = expected.split_first_chunk().ok_or("puntatore atteso")?;
        let [x, y]: [u8; 2] = *spot;
        let end = self.limit();
        loop {
            let found = self
                .viewer
                .cursor(end)
                .map_err(|error| format!("puntatore \"{name}\": {error}"))?;
            let is_same = |(found, expected): (&[u8; 4], &[u8; 4])| {
                let [red, green, blue, alpha] = *expected;
                *found == [blue, green, red, alpha]
            };
            let pixels = pixels.as_chunks().0;
            if found.spot == (x.into(), y.into()) && found.pixels.iter().zip(pixels).all(is_same) {
                return Ok(());
            }
        }
    }

    /// Attende che la scheda grafica mostri il puntatore dov'è, o che non lo mostri.
    pub(crate) fn see_pointer(&self, is_shown: bool) -> Result<(), Error> {
        let end = self.limit();
        let place = format!("x {}, y {},", self.pointer.0, self.pointer.1);
        loop {
            let trace = fs::read_to_string(trace(self.directory))?;
            // Una riga può essere ancora incompleta.
            let last = trace.rsplit_once('\n').map_or("", |(lines, _)| lines);
            let last = last.lines().last().unwrap_or_default();
            // Spostare il puntatore non ne indica l'immagine, toglierlo sì.
            let is_hidden = last.contains("update, res 0x0");
            if is_hidden != is_shown && (is_hidden || last.contains(&place)) {
                return Ok(());
            }
            if Instant::now() >= end {
                return Err(format!("puntatore errato: {last}, atteso {place}").into());
            }
            thread::sleep(POLL_INTERVAL);
        }
    }

    /// Il computer o il servizio grafico è ripartito, e con esso il puntatore.
    pub(crate) fn center_pointer(&mut self) {
        self.pointer = CENTER;
    }

    pub(crate) fn set_pointer(&mut self, position: (i64, i64)) {
        self.pointer = position;
    }

    /// Il puntatore resta dov'era, ma con questo ingrandimento, in percentuale, ogni punto occupa più pixel.
    pub(crate) fn enlarge(&mut self, percent: i64) {
        let (x, y) = self.pointer;
        self.pointer = (x * 100 / percent, y * 100 / percent);
    }

    /// Di quanto il puntatore segue il mouse, in percentuale. Deve dividere 100, o le mosse si arrotondano.
    pub(crate) fn set_speed(&mut self, percent: i64) {
        self.speed = percent;
    }

    pub(crate) fn point(&mut self, x: i64, y: i64) -> Result<(), Error> {
        let (from_x, from_y) = std::mem::replace(&mut self.pointer, (x, y));
        let moved = |by: i64| by * 100 / self.speed;
        let moved = [
            axis("rel", "x", moved(x - from_x)),
            axis("rel", "y", moved(y - from_y)),
        ];
        self.use_pointer(&moved)
    }

    pub(crate) fn button(&mut self, name: &str, is_pressed: bool) -> Result<(), Error> {
        self.use_pointer(&[button(name, is_pressed)])
    }

    fn use_pointer(&mut self, events: &[String]) -> Result<(), Error> {
        send_to(&mut self.qmp, CARD, events)?;
        thread::sleep(self.pause);
        Ok(())
    }

    pub(crate) fn press(&mut self, is_pressed: bool) -> Result<(), Error> {
        self.button("left", is_pressed)
    }

    fn click(&mut self, x: i64, y: i64) -> Result<(), Error> {
        self.point(x, y)?;
        self.press(true)?;
        self.press(false)
    }

    /// Rallenta le azioni per tastiera e puntatore USB.
    pub(crate) fn use_usb(&mut self) {
        self.pause = USB_PAUSE;
    }

    /// Fa clic con una tavoletta, che indica una posizione dello schermo.
    pub(crate) fn tap(&mut self, x: i64, y: i64) -> Result<(), Error> {
        let scale = |value: i64, size: u32| value * i64::from(MAXIMUM) / i64::from(size);
        let place = [
            axis("abs", "x", scale(x, SCREEN.0)),
            axis("abs", "y", scale(y, SCREEN.1)),
        ];
        for events in [
            &place[..],
            &[button("left", true)],
            &[button("left", false)],
        ] {
            send(&mut self.qmp, events)?;
            thread::sleep(self.pause);
        }
        Ok(())
    }

    pub(crate) fn drag(&mut self, from: (i64, i64), to: (i64, i64)) -> Result<(), Error> {
        self.point(from.0, from.1)?;
        self.press(true)?;
        self.point(i64::midpoint(from.0, to.0), i64::midpoint(from.1, to.1))?;
        self.point(to.0, to.1)?;
        self.press(false)
    }

    /// Preme i tasti uno dopo l'altro e li rilascia al contrario.
    pub(crate) fn keys(&mut self, names: &[&str]) -> Result<(), Error> {
        for name in names {
            send(&mut self.qmp, &[key(name, true)])?;
        }
        for name in names.iter().rev() {
            send(&mut self.qmp, &[key(name, false)])?;
        }
        thread::sleep(self.pause);
        Ok(())
    }

    /// Dita affiancate, che si muovono insieme. `None` le solleva.
    pub(crate) fn fingers(
        &mut self,
        kind: &str,
        count: u32,
        place: Option<(u32, u32)>,
    ) -> Result<(), Error> {
        self.fingers_apart(kind, count, place, 50)
    }

    /// Come [`Self::fingers`], con le dita a `gap` pixel l'una dall'altra.
    pub(crate) fn fingers_apart(
        &mut self,
        kind: &str,
        count: u32,
        place: Option<(u32, u32)>,
        gap: u32,
    ) -> Result<(), Error> {
        let mut events = Vec::new();
        for finger in 0..count {
            events.push(touch(kind, finger, "x", 0));
            if let Some((x, y)) = place {
                // Il centro del punto, così l'arrotondamento non lo sposta.
                let scaled = |value: u32, side: u32| (2 * value + 1) * (MAXIMUM + 1) / (2 * side);
                let x = scaled(x + gap * finger, SCREEN.0);
                events.push(touch("data", finger, "x", x));
                events.push(touch("data", finger, "y", scaled(y, SCREEN.1)));
            }
        }
        send(&mut self.qmp, &events)
    }

    pub(crate) fn use_mouse(&mut self) -> Result<(), Error> {
        // La finestra dietro passa davanti e si sposta.
        self.point(500, 240)?;
        self.see_cursor("freccia")?;
        self.see_pointer(true)?;
        self.drag((500, 240), (200, 90))?;
        self.wait("Colori: inattiva")?;
        self.see("spostata")?;
        self.point(582, 431)?;
        self.see_cursor("angolo")?;
        self.drag((582, 431), (642, 471))?;
        self.wait("Testo: 540x360")?;
        self.see("ridimensionata")?;

        self.click(300, 90)?;
        self.click(300, 90)?;
        self.see("ingrandita")?;
        self.click(300, 19)?;
        self.click(300, 19)?;
        self.see("ritornata")?;

        self.click(200, 159)?;
        self.wait("Testo: clic in 100,50")?;
        self.see_cursor("testo")?;
        self.button("wheel-down", true)?;
        self.wait("Testo: scorrimento di 0,48")
    }

    pub(crate) fn use_keyboard(&mut self) -> Result<(), Error> {
        self.keys(&["bracket_left"])?;
        self.keys(&["shift", "a"])?;
        self.keys(&["alt_r", "semicolon"])?;
        send(&mut self.qmp, &[key("b", true)])?;
        thread::sleep(HOLD);
        send(&mut self.qmp, &[key("b", false)])?;
        self.wait("Testo: scritto èA@b")?;
        self.wait("Testo: tasto ripetuto")?;

        self.keys(&["alt", "tab"])?;
        self.wait("Testo: inattiva")?;
        self.keys(&["meta_l", "up"])?;
        self.wait("Colori: 1280x762")?;
        self.keys(&["meta_l", "up"])?;
        self.keys(&["alt", "f7"])?;
        for _ in 0..3 {
            self.keys(&["right"])?;
        }
        self.keys(&["shift", "right"])?;
        self.keys(&["ret"])?;
        self.keys(&["alt", "f8"])?;
        self.keys(&["down"])?;
        self.keys(&["ret"])?;
        self.wait("Colori: 360x256")?;
        self.see("da-tastiera")
    }

    fn use_touch(&mut self) -> Result<(), Error> {
        self.fingers("begin", 1, Some((641, 381)))?;
        self.fingers("end", 1, None)?;
        self.wait("Colori: tocco in 100,50")?;
        self.wait("Colori: tocco finito")?;
        self.see_pointer(false)?;
        self.fingers("begin", 1, Some((700, 310)))?;
        self.fingers("update", 1, Some((760, 350)))?;
        self.fingers("update", 1, Some((800, 390)))?;
        self.fingers("end", 1, None)?;
        self.see("toccata")?;

        // Quattro dita verso l'alto: il gesto è del sistema.
        self.swipe(4, (680, 640))?;
        self.wait("Colori: tocco annullato")?;
        self.wait(OVERVIEW)?;

        // Cinque dita fermano il riconoscimento dei gesti: tutto il resto continua, e i gesti ritornano.
        self.wait_count("Gesti pronti", 1)?;
        self.fingers("begin", 5, Some((680, 640)))?;
        self.wait("Gesti interrotti dalla prova")?;
        self.fingers("end", 5, None)?;
        self.see("toccata")?;
        self.wait_count("Gesti pronti", 2)?;
        self.swipe(4, (680, 640))?;
        self.wait_count(OVERVIEW, 2)
    }

    /// Alcune dita verso l'alto. La prima parte da qui.
    pub(crate) fn swipe(&mut self, count: u32, (x, y): (u32, u32)) -> Result<(), Error> {
        self.fingers("begin", count, Some((x, y)))?;
        for step in 1..=5 {
            // Il riconoscimento attende un poco le altre dita: senza pause il gesto finirebbe prima.
            thread::sleep(STEP);
            self.fingers("update", count, Some((x, y - 50 * step)))?;
        }
        self.fingers("end", count, None)
    }

    /// Chiude le finestre.
    pub(crate) fn finish(&mut self) -> Result<(), Error> {
        self.keys(&["alt", "f4"])?;
        self.wait("Colori: chiusa")?;
        // Il pulsante di chiusura.
        self.point(121, 90)?;
        self.see_pointer(true)?;
        self.press(true)?;
        // Dopo l'ultima finestra la macchina si spegne, a volte prima che QEMU risponda: conta il messaggio.
        let _ = self.press(false);
        self.wait("Testo: chiusa")
    }
}

pub(crate) fn check(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    let mut user = start("interazione", directory, log, end)?;
    user.use_mouse()?;
    user.use_keyboard()?;
    user.use_touch()?;
    user.finish()
}

/// Come [`check`], con una tastiera e un mouse USB.
pub(crate) fn check_usb(directory: &Path, log: &Path, end: Instant) -> Result<(), Error> {
    wait_for(log, "0627:0001, tastiera", end)?;
    wait_for(log, "0627:0001, mouse", end)?;
    let mut user = start("interazione-usb", directory, log, end)?;
    wait_for(
        log,
        "Chiavetta: 1000003 byte, scritto da un altro sistema",
        end,
    )?;
    unplug(&mut user.qmp, external::DEVICES[0])?;
    wait_for(log, "Chiavetta tolta", end)?;
    wait_for(log, "Suono dispositivi.usb-rimosso: ", end)?;
    external::plug_others(&mut user.qmp, log, end)?;
    user.pause = USB_PAUSE;
    user.use_mouse()?;
    user.use_keyboard()?;
    user.finish()
}

fn start<'a>(
    scenario: &'a str,
    directory: &'a Path,
    log: &'a Path,
    end: Instant,
) -> Result<User<'a>, Error> {
    wait_for(log, "Finestre pronte", end)?;
    wait_for(log, "Dispositivi di input pronti", end)?;
    let mut user = User::connect(scenario, directory, log, end)?;
    user.see("aperte")?;
    Ok(user)
}
