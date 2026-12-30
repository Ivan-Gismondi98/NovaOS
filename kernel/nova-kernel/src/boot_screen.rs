//! Disegna la schermata di avvio e i messaggi del kernel nella memoria video, se il loader ne ha fornita una.
//!
//! Su un computer senza porta seriale lo schermo è l'unico modo di sapere perché l'avvio si è fermato.

use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering, fence};
use core::time::Duration;

use nova_boot_protocol::{BootInfo, ColorMask, Framebuffer, RawBootInfo};
use nova_boot_screen::text::{MESSAGES, NORMAL, PROBLEM, STOPPED, TITLE, TextScreen, wrap};
use nova_boot_screen::{BootScreen, Log};
use nova_hal::{Cache, PAGE_SIZE};

use crate::deferred::Work;
use crate::memory::{self, MemoryError};
use crate::{console, time};

/// Parametro di avvio che mostra i messaggi fin dall'inizio.
const SHOW_MESSAGES: &str = "messaggi=schermo";
/// Dopo questo tempo, se nessun driver usa lo schermo, l'avvio ha un problema e si mostrano i messaggi.
const PATIENCE: Duration = Duration::from_secs(60);
/// Inizio della riga scritta da un panic, da cui il testo cambia colore.
pub(crate) const PROBLEM_MARK: &str = "[PANIC]";
/// Byte degli ultimi messaggi mostrati insieme. Stanno sullo stack, che durante un'eccezione è piccolo.
const SHOWN: usize = 4096;

/// Schermo su cui scrivere. Chi scrive può essere un panic, che non deve attendere nessuno: per questo non c'è un
/// blocco. Le altre scritture avvengono con il blocco di `console`.
struct Target {
    /// Nullo se non c'è uno schermo.
    start: AtomicPtr<u8>,
    width: AtomicU32,
    height: AtomicU32,
    pitch: AtomicU32,
    /// Dimensione e posizione di rosso, verde e blu.
    colors: [AtomicU32; 3],
}

static TARGET: Target = Target {
    start: AtomicPtr::new(ptr::null_mut()),
    width: AtomicU32::new(0),
    height: AtomicU32::new(0),
    pitch: AtomicU32::new(0),
    colors: [const { AtomicU32::new(0) }; 3],
};

/// Vero se ogni messaggio compare subito.
static IS_LIVE: AtomicBool = AtomicBool::new(false);
/// Vero da quando un programma usa lo schermo.
static IS_TAKEN: AtomicBool = AtomicBool::new(false);
/// Posizione del prossimo carattere.
static COLUMN: AtomicU32 = AtomicU32::new(0);
static ROW: AtomicU32 = AtomicU32::new(0);

pub(crate) static LOG: Log = Log::new();

/// Permette di mostrare un errore prima che il kernel abbia le proprie tabelle di pagina: quelle del loader contengono
/// lo schermo.
pub(crate) fn use_loader_map(raw: &RawBootInfo) {
    let Some(screen) = raw.screen() else {
        return;
    };
    if let Some(address) = raw.direct_map_offset.checked_add(screen.range.start()) {
        TARGET.set(ptr::with_exposed_provenance_mut(address as usize), &screen);
    }
}

/// Da chiamare prima di abbandonare le tabelle del loader, o quando la scheda smette di mostrare l'immagine del firmware.
pub(crate) fn forget() {
    TARGET.start.store(ptr::null_mut(), Ordering::Release);
}

/// Un programma sta per usare lo schermo: da ora il kernel vi scrive solo in caso di panic.
pub(crate) fn hand_over() {
    IS_TAKEN.store(true, Ordering::Relaxed);
    IS_LIVE.store(false, Ordering::Relaxed);
}

/// Mostra i messaggi se tra un minuto lo schermo è ancora libero.
pub(crate) fn watch() {
    if TARGET.get().is_none() {
        return;
    }
    let work = Work {
        run: |_| {
            if !IS_TAKEN.load(Ordering::Relaxed) && !IS_LIVE.load(Ordering::Relaxed) {
                console::with_output(show_messages);
            }
        },
        argument: 0,
    };
    // Senza un timer libero manca solo questo aiuto.
    let _ = time::after(PATIENCE, work);
}

/// Sostituisce la schermata di avvio con i messaggi già scritti, a cui si aggiungeranno i prossimi.
fn show_messages() {
    let Some((video, grid)) = TARGET.get() else {
        return;
    };
    video.clear(&grid);
    let mut row = 0;
    print_row(&video, &grid, &mut row, MESSAGES, TITLE);
    // Restano libere le righe per i messaggi seguenti.
    let rows = grid.rows.saturating_sub(row) / 2;
    print_tail(&video, &grid, &mut row, rows);
    COLUMN.store(0, Ordering::Relaxed);
    ROW.store(row, Ordering::Relaxed);
    IS_LIVE.store(true, Ordering::Relaxed);
}

/// Aggiunge un testo, se i messaggi sono visibili. Dopo l'ultima riga ricomincia dalla prima: rileggere la memoria
/// video per spostarne il contenuto sarebbe molto lento.
pub(crate) fn write(text: &str) {
    if !IS_LIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some((video, grid)) = TARGET.get() else {
        return;
    };
    if grid.rows < 3 || grid.columns == 0 {
        return;
    }
    let mut column = COLUMN.load(Ordering::Relaxed);
    let mut row = ROW.load(Ordering::Relaxed);
    for character in text.chars() {
        if character == '\n' || column >= grid.columns {
            column = 0;
            row += 1;
        }
        if row >= grid.rows {
            // La prima riga è il titolo.
            row = 1;
        }
        if column == 0 {
            // Anche la riga successiva, così si vede dove finiscono i messaggi nuovi.
            for row in [row, row + 1] {
                video.print(&grid, row, "", NORMAL);
            }
        }
        if character != '\n' {
            video.draw(&grid, (column, row), character, NORMAL);
            column += 1;
        }
    }
    fence(Ordering::SeqCst);
    COLUMN.store(column, Ordering::Relaxed);
    ROW.store(row, Ordering::Relaxed);
}

/// Sostituisce tutto con un testo, che resta com'è: i prossimi messaggi non compaiono. Da chiamare dentro
/// `console::with_output`.
pub(crate) fn show_page(title: &str, text: &str) {
    IS_LIVE.store(false, Ordering::Relaxed);
    let Some((video, grid)) = TARGET.get() else {
        return;
    };
    video.clear(&grid);
    let mut row = 0;
    print_row(&video, &grid, &mut row, title, TITLE);
    for line in text.lines() {
        print_row(&video, &grid, &mut row, line, NORMAL);
    }
    fence(Ordering::SeqCst);
}

/// Mostra il motivo per cui il kernel si è fermato, preceduto dagli ultimi messaggi. Va chiamata dopo averlo scritto, con
/// gli altri processori fermi.
pub(crate) fn show_failure() {
    let Some((video, grid)) = TARGET.get() else {
        return;
    };
    video.clear(&grid);
    let mut row = 0;
    let texts = [
        (STOPPED, TITLE),
        (
            "Fotografa questa schermata: dice che cosa è successo. Poi spegni il computer tenendo premuto il \
             pulsante di accensione.",
            NORMAL,
        ),
        ("", NORMAL),
    ];
    for (text, color) in texts {
        print_row(&video, &grid, &mut row, text, color);
    }
    let rows = grid.rows.saturating_sub(row);
    print_tail(&video, &grid, &mut row, rows);
}

/// Scrive un testo su una o più righe.
fn print_row(video: &Video, grid: &TextScreen, row: &mut u32, text: &str, color: [u8; 3]) {
    if text.is_empty() {
        *row += 1;
    }
    for line in wrap(text, grid.columns) {
        video.print(grid, *row, line, color);
        *row += 1;
    }
}

/// Scrive gli ultimi messaggi, al massimo su `rows` righe.
fn print_tail(video: &Video, grid: &TextScreen, row: &mut u32, rows: u32) {
    let mut buffer = [0; SHOWN];
    let text = LOG.tail(&mut buffer);
    let count = wrap(text, grid.columns).count();
    let skipped = count.saturating_sub(rows as usize);
    let mut color = NORMAL;
    for (index, line) in wrap(text, grid.columns).enumerate() {
        if line.starts_with(PROBLEM_MARK) {
            color = PROBLEM;
        }
        if index >= skipped {
            video.print(grid, *row, line, color);
            *row += 1;
        }
    }
    fence(Ordering::SeqCst);
}

impl Target {
    fn set(&self, start: *mut u8, screen: &Framebuffer) {
        self.width.store(screen.width, Ordering::Relaxed);
        self.height.store(screen.height, Ordering::Relaxed);
        self.pitch.store(screen.pitch, Ordering::Relaxed);
        for (place, color) in self
            .colors
            .iter()
            .zip([screen.red, screen.green, screen.blue])
        {
            let value = u32::from(color.size) << 8 | u32::from(color.shift);
            place.store(value, Ordering::Relaxed);
        }
        self.start.store(start, Ordering::Release);
    }

    fn get(&self) -> Option<(Video, TextScreen)> {
        let start = self.start.load(Ordering::Acquire);
        if start.is_null() {
            return None;
        }
        let video = Video {
            start,
            width: self.width.load(Ordering::Relaxed),
            height: self.height.load(Ordering::Relaxed),
            pitch: self.pitch.load(Ordering::Relaxed),
        };
        let [red, green, blue] = self.colors.each_ref().map(|color| {
            let [_, _, size, shift] = color.load(Ordering::Relaxed).to_be_bytes();
            ColorMask { size, shift }
        });
        let grid = TextScreen::new(video.width, video.height, [red, green, blue]);
        Some((video, grid))
    }
}

/// Lo schermo è facoltativo: un problema si segnala e l'avvio continua.
pub(crate) fn show(info: &BootInfo<'_>) {
    // Un framebuffer non valido è già stato segnalato nel riepilogo.
    let Ok(Some(screen)) = info.framebuffer() else {
        return;
    };
    match map(&screen) {
        Ok(video) => {
            let image = BootScreen::new(&screen);
            video.each_pixel(|x, y, pixel| {
                // SAFETY: `each_pixel` fornisce solo indirizzi allineati dentro alla mappatura.
                unsafe { pixel.write_volatile(image.pixel(x, y)) }
            });
            // Le scritture possono essere ancora in attesa nel processore.
            fence(Ordering::SeqCst);
            TARGET.set(video.start, &screen);
            println!("Schermata di avvio mostrata");
            let options = info.command_line().unwrap_or_default();
            if options
                .split_ascii_whitespace()
                .any(|option| option == SHOW_MESSAGES)
            {
                console::with_output(show_messages);
            }
        }
        Err(error) => println!("Schermata di avvio assente: {error:?}"),
    }
}

/// Rilegge la memoria video e conta i pixel diversi da quelli della schermata di avvio.
pub(crate) fn wrong_pixels(screen: &Framebuffer) -> Result<usize, MemoryError> {
    let image = BootScreen::new(screen);
    compare(screen, |x, y| image.pixel(x, y))
}

/// Rilegge la memoria video e conta i pixel diversi da `expected`. Serve alle prove.
pub(crate) fn compare(
    screen: &Framebuffer,
    expected: impl Fn(u32, u32) -> u32,
) -> Result<usize, MemoryError> {
    let used = [screen.red, screen.green, screen.blue]
        .into_iter()
        .fold(0, |bits, color| {
            bits | (((1_u64 << color.size) - 1) << color.shift) as u32
        });
    let mut wrong = 0;
    map(screen)?.each_pixel(|x, y, pixel| {
        // SAFETY: come in `show`.
        let found = unsafe { pixel.read_volatile() };
        // I bit che non appartengono a un colore possono avere qualunque valore.
        wrong += usize::from(found & used != expected(x, y) & used);
    });
    Ok(wrong)
}

#[derive(Clone, Copy)]
struct Video {
    start: *mut u8,
    width: u32,
    height: u32,
    pitch: u32,
}

impl Video {
    fn clear(&self, grid: &TextScreen) {
        let background = grid.background();
        self.each_pixel(|_, _, pixel| {
            // SAFETY: come in `show`.
            unsafe { pixel.write_volatile(background) }
        });
    }

    /// Scrive una riga intera, cancellando ciò che conteneva.
    fn print(&self, grid: &TextScreen, row: u32, text: &str, color: [u8; 3]) {
        let characters = text.chars().chain(core::iter::repeat(' '));
        for (column, character) in (0..grid.columns).zip(characters) {
            self.draw(grid, (column, row), character, color);
        }
    }

    fn draw(&self, grid: &TextScreen, place: (u32, u32), character: char, color: [u8; 3]) {
        grid.draw(place, character, color, |x, y, value| {
            let offset = y as usize * self.pitch as usize + x as usize * 4;
            let pixel: *mut u32 = self.start.wrapping_add(offset).cast();
            // SAFETY: la griglia sta dentro allo schermo, le cui righe contengono `width` punti da 4 byte. Il valore
            // esiste solo finché lo schermo resta mappato.
            unsafe { pixel.write_volatile(value) }
        });
    }

    fn each_pixel(&self, mut action: impl FnMut(u32, u32, *mut u32)) {
        for y in 0..self.height {
            for x in 0..self.width {
                let offset = y as usize * self.pitch as usize + x as usize * 4;
                action(x, y, self.start.wrapping_add(offset).cast());
            }
        }
    }
}

fn map(screen: &Framebuffer) -> Result<Video, MemoryError> {
    let start = screen.range.start();
    let first_page = start & !(PAGE_SIZE - 1);
    let length = (screen.range.end() - first_page).next_multiple_of(PAGE_SIZE);
    let address =
        memory::map_outside(first_page, length, Cache::WriteCombining)? + (start - first_page);
    Ok(Video {
        start: ptr::with_exposed_provenance_mut(address as usize),
        width: screen.width,
        height: screen.height,
        pitch: screen.pitch,
    })
}
