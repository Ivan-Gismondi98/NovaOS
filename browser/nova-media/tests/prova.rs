//! File piccoli, letti come se arrivassero dalla rete. A ogni secondo cambiano insieme colore e nota.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard};
use std::thread;
use std::time::{Duration, Instant};

use nova_media::{
    Feed, Fetch, Frame, News, Picture, Player, RATE, Screen, Speaker, Support, support,
};

const COLORS: [[u8; 3]; 4] = [[0, 0, 255], [0, 255, 0], [255, 0, 0], [255, 255, 255]];
/// I file rovinati si leggono tutti insieme, e occupano il computer: le prove che misurano il tempo attendono.
static QUIET: RwLock<()> = RwLock::new(());
const LIMIT: Duration = Duration::from_secs(20);

/// Un altoparlante che fa uscire il suono con un ritardo, a scatti come una scheda vera.
#[derive(Default)]
struct Horn {
    /// Ogni suono, con l'istante in cui comincia a uscire.
    state: Mutex<(Vec<Frame>, u64, Option<Instant>)>,
    is_broken: AtomicBool,
}

impl Horn {
    fn out(&self, state: &(Vec<Frame>, u64, Option<Instant>)) -> u64 {
        let Some(begin) = state.2.filter(|_| !self.is_broken.load(Ordering::Relaxed)) else {
            return state.1;
        };
        let played = (begin.elapsed().as_millis() as u64 / 10 * 10) * u64::from(RATE) / 1000;
        (state.1 + played).min(state.0.len() as u64)
    }
}

impl Speaker for Horn {
    fn play(&self, frames: &[Frame]) {
        let mut state = self.state.lock().unwrap();
        let out = self.out(&state);
        if state.2.is_none() || out == state.0.len() as u64 {
            state.1 = out;
            state.2 = Some(Instant::now());
        }
        state.0.extend_from_slice(frames);
    }

    fn hush(&self) {
        let mut state = self.state.lock().unwrap();
        let out = self.out(&state);
        state.0.truncate(out as usize);
        state.1 = out;
        state.2 = None;
    }

    fn heard(&self) -> u64 {
        self.out(&self.state.lock().unwrap())
    }
}

#[derive(Default)]
struct Wall {
    news: Mutex<Vec<News>>,
    /// Il colore al centro, e quanto suono era uscito quando è comparso.
    colors: Mutex<Vec<(usize, u64)>>,
    pictures: AtomicU64,
    horn: Arc<Horn>,
}

impl Screen for Wall {
    fn show(&self, picture: Picture) {
        self.pictures.fetch_add(1, Ordering::Relaxed);
        assert_eq!(
            picture.pixels.len(),
            (picture.width * picture.height * 4) as usize
        );
        let place = (picture.height / 2 * picture.width + picture.width / 2) as usize * 4;
        let pixel = &picture.pixels[place..place + 3];
        let is_near = |color: &[u8; 3]| {
            pixel
                .iter()
                .zip(color)
                .all(|(one, other)| one.abs_diff(*other) < 24)
        };
        let color = COLORS.iter().position(is_near).unwrap_or(9);
        self.colors.lock().unwrap().push((color, self.horn.heard()));
    }

    fn tell(&self, news: News) {
        self.news.lock().unwrap().push(news);
    }
}

/// Un sito: manda il file a pezzi, da dove glielo si chiede.
struct Site {
    data: Vec<u8>,
    feed: OnceLock<Feed>,
    /// Quale invio è quello buono.
    turn: AtomicU64,
    restarts: AtomicU64,
    can_restart: bool,
    pause: Duration,
    /// Byte mandati insieme.
    piece: usize,
}

impl Site {
    fn send(self: &Arc<Self>, from: u64) {
        let site = self.clone();
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(5));
            let feed = site.feed.wait();
            for part in site.data[(from as usize).min(site.data.len())..].chunks(site.piece) {
                if site.turn.load(Ordering::SeqCst) != turn || feed.push(part).is_err() {
                    return;
                }
                thread::sleep(site.pause);
            }
            feed.end();
        });
    }
}

struct Link(Arc<Site>);

impl Fetch for Link {
    fn restart(&self, from: u64) -> bool {
        self.0.restarts.fetch_add(1, Ordering::Relaxed);
        if self.0.can_restart {
            self.0.send(from);
        }
        self.0.can_restart
    }
}

fn quiet() -> RwLockReadGuard<'static, ()> {
    QUIET.read().unwrap_or_else(|error| error.into_inner())
}

struct Test {
    wall: Arc<Wall>,
    horn: Arc<Horn>,
    player: Player,
    site: Arc<Site>,
}

impl Test {
    fn new(data: &[u8], can_restart: bool) -> Self {
        Self::with(data, can_restart, Duration::ZERO)
    }

    fn with(data: &[u8], can_restart: bool, pause: Duration) -> Self {
        Self::by(data, can_restart, pause, 4096)
    }

    fn by(data: &[u8], can_restart: bool, pause: Duration, piece: usize) -> Self {
        let site = Arc::new(Site {
            data: data.to_vec(),
            feed: OnceLock::new(),
            turn: AtomicU64::new(0),
            restarts: AtomicU64::new(0),
            can_restart,
            pause,
            piece,
        });
        let feed = Feed::new(Box::new(Link(site.clone())));
        assert!(site.feed.set(feed.clone()).is_ok());
        feed.set_can_restart(can_restart);
        feed.set_size(data.len() as u64);
        site.send(0);
        let horn = Arc::new(Horn::default());
        let wall = Arc::new(Wall {
            horn: horn.clone(),
            ..Wall::default()
        });
        let player = Player::new(feed, wall.clone(), horn.clone());
        Self {
            wall,
            horn,
            player,
            site,
        }
    }

    fn wait(&self, what: &str, is_it: impl Fn(&News) -> bool) -> News {
        let begin = Instant::now();
        loop {
            let news = self.wall.news.lock().unwrap();
            if let Some(found) = news.iter().find(|news| is_it(news)) {
                return found.clone();
            }
            assert!(
                begin.elapsed() < LIMIT,
                "{what}: {:?}",
                &news[news.len().saturating_sub(12)..]
            );
            drop(news);
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Nota che si sente in un tratto di suono.
    fn note(&self, from: usize) -> Option<usize> {
        let state = self.horn.state.lock().unwrap();
        let part = state.0.get(from..from + RATE as usize / 20)?;
        // Quante volte passa dallo zero salendo, in un ventesimo di secondo: 400 Hz sono 20.
        let ups = part
            .windows(2)
            .filter(|pair| pair[0][0] < 0.0 && pair[1][0] >= 0.0)
            .count();
        [20, 40, 80, 160]
            .iter()
            .position(|expected| ups.abs_diff(*expected) <= expected / 10 + 1)
    }

    fn pictures(&self) -> u64 {
        self.wall.pictures.load(Ordering::Relaxed)
    }
}

const FILM: &[u8] = include_bytes!("file/colori.webm");

#[test]
fn a_film_shows_every_color_with_its_note() {
    let _quiet = quiet();
    for can_restart in [true, false] {
        let test = Test::new(FILM, can_restart);
        let News::Known(info) = test.wait("contenuto", |news| matches!(news, News::Known(_)))
        else {
            panic!()
        };
        assert_eq!(
            (info.size, info.has_sound, info.is_seekable),
            (Some((320, 180)), true, can_restart)
        );
        assert!(
            (info.duration.unwrap().as_secs_f64() - 4.0).abs() < 0.1,
            "{info:?}"
        );
        test.wait("fermo", |news| *news == News::Paused);
        assert_eq!(
            test.pictures(),
            1,
            "la prima immagine si vede anche da fermi"
        );
        let begin = Instant::now();
        test.player.play();
        test.wait("fine", |news| *news == News::Ended);
        let length = begin.elapsed().as_secs_f64();
        assert!((3.9..4.8).contains(&length), "{length}");
        assert!(test.pictures() >= 110, "{} immagini", test.pictures());
        // Ogni colore compare quando esce la sua nota, a meno di 50 millesimi di secondo.
        let colors = test.wall.colors.lock().unwrap();
        for color in 0..4 {
            let (_, heard) = *colors.iter().find(|(shown, _)| *shown == color).unwrap();
            let error = heard as f64 / f64::from(RATE) - color as f64;
            assert!(error.abs() < 0.05, "{color}: {error}");
            assert_eq!(test.note(color * RATE as usize + 9600), Some(color));
        }
        assert!(colors.is_sorted_by_key(|(color, _)| *color));
    }
}

#[test]
fn a_jump_lands_on_the_right_picture_and_note() {
    let _quiet = quiet();
    let test = Test::new(FILM, true);
    test.player.play();
    test.wait(
        "avvio",
        |news| matches!(news, News::Position(time) if *time > 0.3),
    );
    for (time, color) in [(2.5, 2), (0.5, 0), (3.2, 3)] {
        test.wall.news.lock().unwrap().clear();
        let before = test.wall.colors.lock().unwrap().len();
        test.player.seek(time);
        test.wait("salto", |news| *news == News::Seeked(time));
        test.wait(
            "prosegue",
            |news| matches!(news, News::Position(now) if (time + 0.15..time + 0.5).contains(now)),
        );
        let heard = test.horn.heard() as usize;
        assert_eq!(test.note(heard - 4800), Some(color), "{time}");
        let colors = test.wall.colors.lock().unwrap();
        // Una già in cammino può comparire ancora.
        assert!(
            colors[before + 1..]
                .iter()
                .all(|(shown, _)| *shown == color),
            "{time}: {:?}",
            &colors[before..]
        );
    }
}

#[test]
fn a_pause_loses_nothing() {
    let _quiet = quiet();
    let test = Test::new(FILM, true);
    test.player.play();
    test.wait(
        "avvio",
        |news| matches!(news, News::Position(time) if *time > 0.5),
    );
    test.player.pause();
    test.wait("pausa", |news| *news == News::Paused);
    thread::sleep(Duration::from_millis(100));
    let (heard, pictures) = (test.horn.heard(), test.pictures());
    thread::sleep(Duration::from_millis(300));
    assert_eq!((test.horn.heard(), test.pictures()), (heard, pictures));
    test.player.play();
    test.wait("fine", |news| *news == News::Ended);
    let total = test.horn.heard() as f64 / f64::from(RATE);
    assert!((total - 4.0).abs() < 0.06, "{total}");
}

#[test]
fn after_the_end_it_starts_again() {
    let _quiet = quiet();
    let test = Test::new(FILM, true);
    test.player.seek(3.5);
    test.player.play();
    test.wait("fine", |news| *news == News::Ended);
    test.player.pause();
    let heard = test.horn.heard();
    test.wall.news.lock().unwrap().clear();
    test.player.seek(0.0);
    test.player.play();
    test.wait("ripartenza", |news| *news == News::Seeked(0.0));
    test.wait("seconda fine", |news| *news == News::Ended);
    let total = (test.horn.heard() - heard) as f64 / f64::from(RATE);
    assert!((total - 4.0).abs() < 0.06, "{total}");
}

#[test]
fn volume_silence_and_speed() {
    let _alone = QUIET.write().unwrap_or_else(|error| error.into_inner());
    let test = Test::new(FILM, true);
    let peak = |test: &Test, from: usize| {
        let state = test.horn.state.lock().unwrap();
        state.0[from..]
            .iter()
            .fold(0.0, |peak: f32, frame| peak.max(frame[0].abs()))
    };
    test.player.set_volume(0.25);
    test.player.play();
    test.wait(
        "avvio",
        |news| matches!(news, News::Position(time) if *time > 0.3),
    );
    let quiet = peak(&test, 0);
    assert!((0.05..0.25).contains(&quiet), "{quiet}");
    test.player.set_muted(true);
    thread::sleep(Duration::from_millis(100));
    let from = test.horn.state.lock().unwrap().0.len();
    thread::sleep(Duration::from_millis(200));
    assert!(peak(&test, from) == 0.0);
    test.player.set_muted(false);
    test.player.set_rate(2.0);
    let begin = Instant::now();
    test.wait("fine", |news| *news == News::Ended);
    let length = begin.elapsed().as_secs_f64();
    assert!((1.2..2.2).contains(&length), "{length}");
}

#[test]
fn without_a_speaker_the_film_goes_on() {
    let _quiet = quiet();
    let test = Test::new(FILM, true);
    test.horn.is_broken.store(true, Ordering::Relaxed);
    test.player.play();
    let begin = Instant::now();
    test.wait("fine", |news| *news == News::Ended);
    assert!(
        (3.5..8.0).contains(&begin.elapsed().as_secs_f64()),
        "{:?}",
        begin.elapsed()
    );
}

#[test]
fn a_slow_site_makes_it_wait_and_then_go_on() {
    let _quiet = quiet();
    let test = Test::with(FILM, true, Duration::from_millis(900));
    test.player.play();
    let begin = Instant::now();
    test.wait("contenuto", |news| matches!(news, News::Known(_)));
    // Bastano i primi pezzi.
    assert!(
        begin.elapsed() < Duration::from_secs(3),
        "{:?}",
        begin.elapsed()
    );
    test.wait("attesa", |news| *news == News::Waiting);
    test.wait("fine", |news| *news == News::Ended);
    let total = test.horn.heard() as f64 / f64::from(RATE);
    assert!((total - 4.0).abs() < 0.1, "{total}");
}

#[test]
fn every_sound_format() {
    let _quiet = quiet();
    let files: [(&str, &[u8]); 8] = [
        ("mp3", include_bytes!("file/suoni.mp3")),
        ("flac", include_bytes!("file/suoni.flac")),
        ("ogg", include_bytes!("file/suoni.ogg")),
        ("opus", include_bytes!("file/suoni.opus")),
        ("wav", include_bytes!("file/suoni.wav")),
        ("mp4", include_bytes!("file/colori.mp4")),
        // Sei canali: le note stanno a sinistra, al centro e dietro a sinistra; negli altri c'è altro.
        ("sei canali, webm", include_bytes!("file/sei.webm")),
        ("sei canali, mp4", include_bytes!("file/sei.mp4")),
    ];
    let tests = files.map(|(name, data)| (name, Test::new(data, true)));
    for (_, test) in &tests {
        test.player.play();
    }
    for (name, test) in &tests {
        test.wait(name, |news| *news == News::Ended);
        for note in 0..4 {
            let place = note * RATE as usize + 14_400;
            assert_eq!(test.note(place), Some(note), "{name}, nota {note}");
        }
        let total = test.horn.heard() as f64 / f64::from(RATE);
        assert!((total - 4.0).abs() < 0.12, "{name}: {total}");
    }
}

/// Silenzio senza compressione, circa di questa grandezza.
fn wave(size: u32) -> Vec<u8> {
    let mut wave = include_bytes!("file/suoni.wav")[..44].to_vec();
    let rate = 48_000_u32;
    let data = size / 4 * 4;
    wave[4..8].copy_from_slice(&(data + 36).to_le_bytes());
    wave[16..20].copy_from_slice(&16_u32.to_le_bytes());
    wave[20..24].copy_from_slice(&[1, 0, 2, 0]);
    wave[24..28].copy_from_slice(&rate.to_le_bytes());
    wave[28..32].copy_from_slice(&(rate * 4).to_le_bytes());
    wave[32..36].copy_from_slice(&[4, 0, 16, 0]);
    wave[36..40].copy_from_slice(b"data");
    wave[40..44].copy_from_slice(&data.to_le_bytes());
    wave.resize(44 + data as usize, 0);
    wave
}

#[test]
fn a_long_file_is_read_in_pieces() {
    let _quiet = quiet();
    // Un minuto e mezzo senza compressione.
    let wave = wave(17 << 20);
    let test = Test::new(&wave, true);
    test.player.play();
    test.wait(
        "avvio",
        |news| matches!(news, News::Position(time) if *time > 0.5),
    );
    let (parts, _) = test.player.feed().received();
    let received: u64 = parts.iter().map(|part| part.end - part.start).sum();
    assert!(received < 14 << 20, "{received}");
    test.player.seek(85.0);
    test.wait("salto", |news| *news == News::Seeked(85.0));
    test.wait("fine", |news| *news == News::Ended);
    assert!(test.site.restarts.load(Ordering::Relaxed) >= 1);
    let (parts, _) = test.player.feed().received();
    assert_eq!(parts.last().unwrap().end, wave.len() as u64);
}

/// Un file più grande della memoria del lettore, dato tutto insieme come fa Servo con quelli che ha già.
#[test]
fn a_big_file_can_come_in_one_piece() {
    // Copiare tanti byte disturberebbe le prove che misurano il tempo.
    let _alone = QUIET.write().unwrap_or_else(|error| error.into_inner());
    let wave = wave(90 << 20);
    let test = Test::by(&wave, true, Duration::ZERO, usize::MAX);
    test.player.play();
    test.wait("avvio", |news| *news == News::Playing);
    thread::sleep(Duration::from_millis(500));
    assert_eq!(test.site.restarts.load(Ordering::Relaxed), 0);
    let end = (wave.len() - 44) as f64 / f64::from(RATE * 4);
    test.player.seek(end - 1.0);
    test.wait("fine", |news| *news == News::Ended);
    assert!(test.site.restarts.load(Ordering::Relaxed) <= 3);
}

#[test]
fn a_damaged_file_never_stops_the_program() {
    let _alone = QUIET.write().unwrap_or_else(|error| error.into_inner());
    let mut seed = 7_u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed as usize
    };
    let files: [&[u8]; 4] = [
        FILM,
        include_bytes!("file/suoni.mp3"),
        include_bytes!("file/suoni.ogg"),
        include_bytes!("file/colori.mp4"),
    ];
    let tests: Vec<_> = (0..48)
        .map(|index| {
            let mut data = files[index % 4].to_vec();
            for _ in 0..1 << (index / 4 % 8) {
                let place = next() % data.len();
                data[place] = next() as u8;
            }
            if index % 3 == 0 {
                data.truncate(next() % data.len());
            }
            let test = Test::new(&data, true);
            test.player.set_rate(4.0);
            test.player.play();
            test
        })
        .collect();
    for (index, test) in tests.iter().enumerate() {
        test.wait(&index.to_string(), |news| {
            matches!(news, News::Ended | News::Failed(_))
        });
    }
}

#[test]
fn what_can_be_played() {
    for kind in [
        r#"video/webm; codecs="vp9, opus""#,
        r#"video/webm; codecs="vp09.00.51.08.01.01.01.01.00""#,
        "audio/webm;codecs=opus",
        r#"video/mp4; codecs="vp09.00.10.08,opus""#,
        r#"audio/ogg; codecs="vorbis""#,
    ] {
        assert_eq!(support(kind), Support::Yes, "{kind}");
    }
    for kind in [
        "video/webm",
        "audio/mpeg",
        "audio/ogg",
        "AUDIO/WAV",
        "audio/flac",
    ] {
        assert_eq!(support(kind), Support::Maybe, "{kind}");
    }
    for kind in [
        "",
        "video/mp4",
        r#"video/mp4; codecs="avc1.42E01E, mp4a.40.2""#,
        r#"video/webm; codecs="vp8, vorbis""#,
        r#"video/webm; codecs="av01.0.05M.08""#,
        "application/vnd.apple.mpegurl",
    ] {
        assert_eq!(support(kind), Support::No, "{kind}");
    }
}
