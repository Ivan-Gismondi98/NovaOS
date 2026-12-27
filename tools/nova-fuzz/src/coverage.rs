//! Parti del codice già eseguite. Le conta il compilatore, se `cargo nova fuzz` glielo chiede: senza quei
//! contatori le modifiche restano casuali, e tutto il resto funziona allo stesso modo.

use std::sync::Mutex;

/// Contatori di una parte del programma, uno per ogni tratto di codice.
struct Region {
    start: *mut u8,
    length: usize,
}

// SAFETY: i contatori valgono per tutta la durata del programma, e si usano solo tenendo il blocco di `REGIONS`.
unsafe impl Send for Region {}

static REGIONS: Mutex<Vec<Region>> = Mutex::new(Vec::new());

/// Chiamata prima di `main` da ogni parte compilata con i contatori.
///
/// # Safety
///
/// I due indirizzi delimitano contatori validi fino alla fine del programma.
// SAFETY: il nome è quello previsto dal compilatore, e nessun altro lo definisce.
#[unsafe(no_mangle)]
unsafe extern "C" fn __sanitizer_cov_8bit_counters_init(start: *mut u8, stop: *mut u8) {
    let length = stop.addr() - start.addr();
    let mut regions = REGIONS.lock().unwrap_or_else(|error| error.into_inner());
    if length > 0 && regions.iter().all(|region| region.start != start) {
        regions.push(Region { start, length });
    }
}

/// Tratti di codice raggiunti finora, con la quantità di passaggi divisa in fasce.
#[derive(Default)]
pub(crate) struct Coverage {
    seen: Vec<u8>,
}

impl Coverage {
    pub(crate) fn is_available() -> bool {
        !regions().is_empty()
    }

    /// Azzera i contatori, da chiamare prima di ogni prova.
    pub(crate) fn start() {
        for region in regions().iter() {
            // SAFETY: l'area è valida, e questo programma esegue una prova alla volta: un incremento perso cambia
            // solo la scelta dei dati successivi.
            unsafe { region.start.write_bytes(0, region.length) };
        }
    }

    /// Vero se dall'ultima [`Self::start`] è successo qualcosa di mai visto.
    pub(crate) fn has_news(&mut self) -> bool {
        let mut has_news = false;
        let mut position = 0;
        for region in regions().iter() {
            self.seen
                .resize(self.seen.len().max(position + region.length), 0);
            let seen = &mut self.seen[position..position + region.length];
            position += region.length;
            // SAFETY: vedere `start`.
            let counters = unsafe { std::slice::from_raw_parts(region.start, region.length) };
            for (seen, count) in seen.iter_mut().zip(counters) {
                let band = band(*count);
                if band & !*seen != 0 {
                    *seen |= band;
                    has_news = true;
                }
            }
        }
        has_news
    }

    /// Tratti raggiunti almeno una volta.
    pub(crate) fn count(&self) -> usize {
        self.seen.iter().filter(|seen| **seen != 0).count()
    }
}

fn regions() -> std::sync::MutexGuard<'static, Vec<Region>> {
    REGIONS.lock().unwrap_or_else(|error| error.into_inner())
}

/// Un bit per fascia: contano le differenze tra uno, pochi e molti passaggi.
fn band(count: u8) -> u8 {
    match count {
        0 => 0,
        1 => 1,
        2 => 2,
        3 => 4,
        4..8 => 8,
        8..16 => 16,
        16..32 => 32,
        32..128 => 64,
        128.. => 128,
    }
}
