//! File piccoli, letti come se arrivassero dalla rete. A ogni secondo cambiano insieme colore e nota.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, RwLockReadGuard};
use std::thread;
use std::time::{Duration, Instant};

use nova_media::{
    End, Feed, Fetch, Frame, News, Picture, Player, RATE, Refusal, Screen, Source, Speaker,
    Support, source_support, support,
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
    /// Millesimi di secondo che escono insieme. Con zero, 10.
    step: AtomicU64,
}

impl Horn {
    fn out(&self, state: &(Vec<Frame>, u64, Option<Instant>)) -> u64 {
        let Some(begin) = state.2.filter(|_| !self.is_broken.load(Ordering::Relaxed)) else {
            return state.1;
        };
        let step = match self.step.load(Ordering::Relaxed) {
            0 => 10,
            step => step,
        };
        let played = (begin.elapsed().as_millis() as u64 / step * step) * u64::from(RATE) / 1000;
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
    widths: Mutex<Vec<u32>>,
    /// Il colore al centro, e quanto suono era uscito quando è comparso.
    colors: Mutex<Vec<(usize, u64)>>,
    pictures: AtomicU64,
    times: Mutex<Vec<Instant>>,
    horn: Arc<Horn>,
}

impl Screen for Wall {
    fn show(&self, picture: Picture) {
        self.pictures.fetch_add(1, Ordering::Relaxed);
        self.times.lock().unwrap().push(Instant::now());
        self.widths.lock().unwrap().push(picture.width);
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
    // Un salto alla fine, da finito, la fa dire di nuovo.
    for _ in 0..5 {
        test.wall.news.lock().unwrap().clear();
        test.player.seek(4.0);
        test.wait("un'altra fine", |news| *news == News::Ended);
    }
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

/// Alcuni dispositivi prendono molto suono per volta: le immagini devono scorrere lo stesso.
#[test]
fn a_card_that_takes_sound_in_bursts_does_not_shake_the_film() {
    let _quiet = quiet();
    let test = Test::new(FILM, true);
    test.horn.step.store(160, Ordering::Relaxed);
    test.player.play();
    test.wait("fine", |news| *news == News::Ended);
    assert!(test.pictures() >= 105, "{} immagini", test.pictures());
    let times = test.wall.times.lock().unwrap();
    let gaps = times.windows(2).skip(10).map(|pair| pair[1] - pair[0]);
    // Il film ne ha una ogni 33 millesimi.
    let long = gaps.filter(|gap| *gap > Duration::from_millis(55)).count();
    assert!(long <= 5, "{long} attese lunghe");
}

/// Dopo ogni pausa il suono riprende da dove era uscito, e le immagini con lui.
#[test]
fn pauses_with_a_slow_card_lose_no_sound() {
    let _quiet = quiet();
    let test = Test::new(FILM, true);
    test.horn.step.store(160, Ordering::Relaxed);
    for _ in 0..4 {
        test.player.play();
        thread::sleep(Duration::from_millis(610));
        test.player.pause();
        thread::sleep(Duration::from_millis(60));
    }
    test.player.play();
    test.wait("fine", |news| *news == News::Ended);
    let total = test.horn.heard() as f64 / f64::from(RATE);
    assert!((total - 4.0).abs() < 0.1, "{total}");
    let colors = test.wall.colors.lock().unwrap();
    for color in 0..4 {
        let (_, heard) = *colors.iter().find(|(shown, _)| *shown == color).unwrap();
        let error = heard as f64 / f64::from(RATE) - color as f64;
        assert!(error.abs() < 0.3, "{color}: {error}");
        assert_eq!(test.note(color * RATE as usize + 9600), Some(color));
    }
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

/// Le stesse immagini di [`FILM`] da sole, in due misure, e lo stesso suono.
const SMALL: &[u8] = include_bytes!("file/pezzi-piccolo.webm");
const LARGE: &[u8] = include_bytes!("file/pezzi-grande.webm");
const TUNE: &[u8] = include_bytes!("file/pezzi-suono.webm");
/// Gli stessi contenuti in frammenti di MP4.
const SMALL_MP4: &[u8] = include_bytes!("file/pezzi-piccolo.mp4");
const TUNE_MP4: &[u8] = include_bytes!("file/pezzi-suono.mp4");

/// L'inizio di un file, e i suoi tratti.
fn cut(data: &[u8]) -> (&[u8], Vec<&[u8]>) {
    let is_mp4 = &data[4..8] == b"ftyp";
    // In MP4 prima del nome c'è la misura.
    let (mark, before) = if is_mp4 {
        (*b"moof", 4)
    } else {
        ([0x1F, 0x43, 0xB6, 0x75], 0)
    };
    let places: Vec<_> = (0..data.len() - 4)
        .filter(|place| data[*place..*place + 4] == mark)
        .map(|place| place - before)
        .collect();
    let ends = places.iter().skip(1).copied().chain([data.len()]);
    let parts = places
        .iter()
        .zip(ends)
        .map(|(start, end)| &data[*start..end]);
    (&data[..places[0]], parts.collect())
}

/// Una pagina che consegna un film.
struct Page {
    test: Test,
    source: Source,
    video: u32,
    sound: u32,
}

impl Page {
    fn new() -> Self {
        Self::with("video/webm; codecs=\"vp9\"", "audio/webm; codecs=\"opus\"")
    }

    fn with(video: &str, sound: &str) -> Self {
        let source = Source::new();
        let test = Test::new(source.link().as_bytes(), false);
        let video = source.add_buffer(video).unwrap();
        let sound = source.add_buffer(sound).unwrap();
        Self {
            test,
            source,
            video,
            sound,
        }
    }

    fn ranges(&self, id: u32) -> Vec<(f64, f64)> {
        let round = |time: f64| (time * 10.0).round() / 10.0;
        let ranges = self.source.buffered(id).into_iter();
        ranges
            .map(|range| (round(range.start), round(range.end)))
            .collect()
    }

    fn count(&self, is_it: impl Fn(&News) -> bool) -> usize {
        let news = self.test.wall.news.lock().unwrap();
        news.iter().filter(|news| is_it(news)).count()
    }
}

#[test]
fn a_page_can_give_a_film_in_pieces() {
    give_in_pieces(&Page::new(), SMALL, TUNE);
}

#[test]
fn a_page_can_give_pieces_of_mp4() {
    let page = Page::with(
        "video/mp4;codecs=\"vp09.00.21.08\";width=\"426\";height=\"240\"",
        "audio/mp4; codecs=\"Opus\"",
    );
    give_in_pieces(&page, SMALL_MP4, TUNE_MP4);
}

fn give_in_pieces(page: &Page, film: &[u8], tune: &[u8]) {
    let _quiet = quiet();
    let (video, pictures) = cut(film);
    let (sound, notes) = cut(tune);
    assert!(pictures.len() > 1 && notes.len() > 1);
    page.source.append(page.video, video).unwrap();
    assert_eq!(page.count(|news| matches!(news, News::Known(_))), 0);
    page.source.append(page.sound, sound).unwrap();
    let News::Known(info) = page
        .test
        .wait("contenuto", |news| matches!(news, News::Known(_)))
    else {
        panic!()
    };
    assert_eq!((info.size, info.has_sound), (Some((320, 180)), true));
    page.test.player.play();
    // Il suono arriva tutto. Le immagini arrivano fino a metà, e poi mancano per un po'.
    for part in &notes {
        page.source.append(page.sound, part).unwrap();
    }
    let half = pictures.len() / 2;
    for part in &pictures[..half] {
        page.source.append(page.video, part).unwrap();
    }
    page.test.wait("parte", |news| *news == News::Playing);
    page.test.wait("attesa", |news| *news == News::Waiting);
    let end = page.source.buffered(page.video)[0].end;
    let Some(News::Position(time)) = page
        .test
        .wall
        .news
        .lock()
        .unwrap()
        .iter()
        .rfind(|news| matches!(news, News::Position(_)))
        .cloned()
    else {
        panic!()
    };
    assert!(
        (time - end).abs() < 0.3,
        "si ferma a {time}, e c'è fino a {end}"
    );
    assert_eq!(page.test.player.buffered().len(), 1);
    // Un pezzo può finire a metà di un'immagine.
    for part in pictures[half..].iter().flat_map(|part| part.chunks(700)) {
        page.source.append(page.video, part).unwrap();
    }
    page.source.set_end(End::Complete);
    page.test.wait("fine", |news| *news == News::Ended);
    // Neanche un computer lento va oltre la fine.
    let end = page.source.duration().unwrap();
    for news in page.test.wall.news.lock().unwrap().iter() {
        assert!(
            !matches!(news, News::Position(time) if *time > end),
            "{news:?}, fine a {end}"
        );
    }
    let colors = page.test.wall.colors.lock().unwrap();
    for color in 0..4 {
        let (_, heard) = *colors.iter().find(|(shown, _)| *shown == color).unwrap();
        let error = heard as f64 / f64::from(RATE) - color as f64;
        assert!(error.abs() < 0.06, "{color}: {error}");
        assert_eq!(page.test.note(color * RATE as usize + 9600), Some(color));
    }
    assert!(colors.is_sorted_by_key(|(color, _)| *color));
    assert!(colors.len() >= 100, "{}", colors.len());
}

#[test]
fn a_page_can_jump_and_change_quality() {
    let _quiet = quiet();
    let page = Page::new();
    let (small, small_parts) = cut(SMALL);
    let (large, large_parts) = cut(LARGE);
    page.source.append(page.sound, TUNE).unwrap();
    page.source.append(page.video, small).unwrap();
    page.source.append(page.video, small_parts[0]).unwrap();
    page.test
        .wait("contenuto", |news| matches!(news, News::Known(_)));
    // Si salta dove non c'è ancora nulla: arriva dopo, ed è di un'altra qualità.
    page.test.player.seek(2.5);
    thread::sleep(Duration::from_millis(100));
    assert_eq!(page.count(|news| matches!(news, News::Seeked(_))), 0);
    page.source.abort(page.video);
    page.source.append(page.video, large).unwrap();
    for part in &large_parts[2..] {
        page.source.append(page.video, part).unwrap();
    }
    page.test.wait("salto", |news| *news == News::Seeked(2.5));
    assert_eq!(
        page.ranges(page.video).len(),
        2,
        "{:?}",
        page.ranges(page.video)
    );
    page.source.set_end(End::Complete);
    page.test.player.play();
    page.test.wait("fine", |news| *news == News::Ended);
    let colors = page.test.wall.colors.lock().unwrap();
    let seen: Vec<_> = colors
        .iter()
        .map(|(color, _)| *color)
        .skip_while(|color| *color == 0)
        .collect();
    assert!(
        seen.is_sorted() && seen.first() == Some(&2) && seen.last() == Some(&3),
        "{seen:?}"
    );
    assert_eq!(page.test.wall.widths.lock().unwrap().last(), Some(&640));
    assert_eq!(page.test.note(RATE as usize + 9600), Some(3));
}

#[test]
fn a_better_quality_replaces_what_is_already_there() {
    let _quiet = quiet();
    let page = Page::new();
    page.source.append(page.sound, TUNE).unwrap();
    page.source.append(page.video, SMALL).unwrap();
    page.test.player.play();
    page.test.wait("parte", |news| *news == News::Playing);
    let (start, parts) = cut(LARGE);
    page.source.append(page.video, start).unwrap();
    // Dal secondo 1 in poi: l'immagine chiave vecchia era a 1,5, e non si deve vedere nulla di rovinato.
    for part in &parts[1..] {
        page.source.append(page.video, part).unwrap();
    }
    assert_eq!(page.ranges(page.video), [(0.0, 4.0)]);
    page.source.set_end(End::Complete);
    page.test.wait("fine", |news| *news == News::Ended);
    let colors = page.test.wall.colors.lock().unwrap();
    assert!(colors.is_sorted_by_key(|(color, _)| *color));
    assert!(colors.len() >= 100, "{}", colors.len());
    let widths = page.test.wall.widths.lock().unwrap();
    assert_eq!(
        widths
            .iter()
            .position(|width| *width == 640)
            .map(|place| place.abs_diff(30) < 6),
        Some(true)
    );
    assert_eq!(page.count(|news| *news == News::Waiting), 0);
}

#[test]
fn what_a_page_gives_is_kept_in_order() {
    let source = Source::new();
    let video = source.add_buffer("video/webm; codecs=vp9").unwrap();
    let ranges = || -> Vec<(i64, i64)> {
        let tenths = |time: f64| (time * 10.0).round() as i64;
        let ranges = source.buffered(video).into_iter();
        ranges
            .map(|range| (tenths(range.start), tenths(range.end)))
            .collect()
    };
    let (start, parts) = cut(LARGE);
    assert_eq!(source.duration(), None);
    assert!(matches!(
        source.append(video, parts[0]),
        Err(Refusal::Damaged(_))
    ));
    source.append(video, start).unwrap();
    assert!(
        source
            .duration()
            .is_some_and(|time| (time - 4.0).abs() < 0.1)
    );
    // In qualunque ordine, e due volte.
    for index in [3, 1, 1, 0] {
        source.append(video, parts[index]).unwrap();
    }
    assert_eq!(ranges(), [(0, 20), (30, 40)]);
    // Togliere un tratto toglie anche ciò che non si capisce più.
    source.remove(video, 0.5..0.6);
    assert_eq!(ranges(), [(0, 5), (10, 20), (30, 40)]);
    source.set_offset(video, 10.0);
    source.append(video, parts[0]).unwrap();
    assert_eq!(ranges()[3], (100, 110));
    source.set_offset(video, 0.0);
    source.set_window(video, 20.0..30.0);
    source.append(video, parts[2]).unwrap();
    assert_eq!(ranges().len(), 4, "fuori dagli istanti voluti");
    source.set_window(video, 0.0..f64::INFINITY);
    source.remove(video, 0.0..f64::INFINITY);
    assert_eq!((ranges().len(), source.size()), (0, 0));
    source.set_sequence(video, true);
    for index in [2, 0] {
        source.append(video, parts[index]).unwrap();
        source.abort(video);
    }
    assert_eq!(ranges(), [(0, 20)]);
    source.set_end(End::Complete);
    assert!(
        source
            .duration()
            .is_some_and(|time| (time - 2.0).abs() < 0.1)
    );
}

#[test]
fn a_page_cannot_give_too_much() {
    let source = Source::new();
    let video = source.add_buffer("video/webm; codecs=vp9").unwrap();
    let mut time = 0.0;
    let mut result = Ok(());
    for _ in 0..20_000 {
        source.set_offset(video, time);
        result = source.append(video, LARGE);
        if result.is_err() {
            break;
        }
        time += 4.0;
    }
    assert_eq!(result, Err(Refusal::Full));
    assert!(
        (50 << 20..64 << 20).contains(&source.size()),
        "{}",
        source.size()
    );
    source.remove(video, 0.0..time / 2.0);
    source.append(video, LARGE).unwrap();
}

#[test]
fn a_strange_page_never_stops_the_program() {
    let source = Source::new();
    let ids: Vec<_> = (0..20)
        .filter_map(|index| {
            let kind = ["webm", "mp4"][index % 2];
            source.add_buffer(&format!("video/{kind}; codecs=\"vp09.00.10.08,opus\""))
        })
        .collect();
    assert_eq!(ids.len(), 16);
    let test = Test::new(source.link().as_bytes(), false);
    test.player.play();
    let mut seed = 7_u64;
    for step in 0..400 {
        let mut dice = |sides: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) % sides
        };
        let id = ids[dice(2) as usize];
        let time =
            |value: u64| [f64::NAN, f64::INFINITY, -1.0, 0.0, 1.0, 2.5, 1e300][value as usize];
        match dice(9) {
            0 => source.remove(id, time(dice(7))..time(dice(7))),
            1 => source.set_offset(id, time(dice(7))),
            2 => source.set_window(id, time(dice(7))..time(dice(7))),
            3 => source.set_sequence(id, dice(2) == 0),
            4 => source.abort(id),
            5 => source.set_end(if dice(2) == 0 {
                End::Open
            } else {
                End::Complete
            }),
            6 => test.player.seek(time(dice(7))),
            7 => source.set_duration(time(dice(7))),
            _ => {
                let mut data = if id == ids[0] { FILM } else { SMALL_MP4 }.to_vec();
                let place = dice(data.len() as u64) as usize;
                data[place] ^= dice(256) as u8;
                let _ = source.append(id, &data);
            }
        }
        let _ = (
            source.whole_buffered(),
            test.player.buffered(),
            test.player.seekable(),
        );
        if step % 20 == 0 {
            thread::sleep(Duration::from_millis(10));
        }
    }
    source.remove_buffer(ids[0]);
    // Un nome inventato è un file che non si conosce.
    let test = Test::new(format!("NOVA-MEDIA-SOURCE:{:032}", 0).as_bytes(), false);
    test.wait("errore", |news| matches!(news, News::Failed(_)));
}

#[test]
fn what_a_page_can_give() {
    for (kind, expected) in [
        ("video/webm; codecs=\"vp9\"", true),
        ("video/webm; codecs=\"vp09.00.51.08.01.01.01.01.00\"", true),
        ("audio/webm; codecs=\"opus\"", true),
        ("audio/webm; codecs=\"opus\"; channels=99", false),
        (
            "video/webm; codecs=\"vp9\"; width=1920; height=1080; framerate=30; bitrate=2000000",
            true,
        ),
        (
            "video/webm; codecs=\"vp9\"; width=1280; height=720; framerate=60",
            true,
        ),
        (
            "video/webm; codecs=\"vp9\"; width=1920; height=1080; framerate=60",
            false,
        ),
        (
            "video/webm; codecs=\"vp9\"; width=3840; height=2160; framerate=30",
            false,
        ),
        ("video/webm; codecs=\"vp9\"; width=99999", false),
        ("video/webm; codecs=\"vp9\"; eotf=smpte2084", false),
        ("video/webm; codecs=\"vp09.02.51.10.01.09.16.09.00\"", false),
        ("video/webm; codecs=\"vp8\"", false),
        ("video/mp4; codecs=\"avc1.42E01E\"", false),
        ("audio/mp4; codecs=\"mp4a.40.2\"", false),
        ("video/mp4; codecs=\"av01.0.08M.08\"", false),
        ("video/mp4; codecs=\"vp09.00.41.08\"; width=1920", true),
        ("audio/mp4; codecs=\"opus\"", true),
        ("audio/mp4; codecs=\"vp09.00.41.08\"", false),
        ("audio/mp4; codecs=\"vorbis\"", false),
        ("video/mp4", false),
        ("video/webm", true),
        ("", false),
    ] {
        assert_eq!(source_support(kind), expected, "{kind}");
    }
}
