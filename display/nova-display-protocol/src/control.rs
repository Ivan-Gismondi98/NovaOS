//! Canali di chi avvia i programmi: ne creano altri, da consegnare insieme al programma.
//!
//! Un canale non può aumentare i propri poteri: chi ne riceve uno per le finestre non può crearne.
//!
//! Se il servizio si interrompe i suoi canali si chiudono. Per questo un programma non ne riceve uno
//! direttamente, ma un ingresso presso chi l'ha avviato: con [`RENEW`] ne ottiene uno, e ogni volta un
//! altro con gli stessi diritti.

use core::time::Duration;

use crate::Title;

/// I 16 bit bassi sono la versione.
pub const PROTOCOL: u32 = 0x4443_0005;
/// Byte di una richiesta, al massimo.
pub const MAX_LENGTH: usize = 6 + MAX_IDENTIFIER + Title::MAX_LENGTH;
/// Byte dell'identificativo di un'applicazione.
const MAX_IDENTIFIER: usize = 64;

/// Richiesta a un ingresso, senza dati: un canale con i diritti stabiliti da chi risponde.
pub const RENEW: u32 = 3;
/// Richiesta a un ingresso, senza dati: un canale verso la finestra di sistema con cui l'utente sceglie un file. Lo usa
/// `applications/nova-file-choice`. Risposta [`reply::FULL`] se ce n'è già una aperta.
pub const CHOOSE_FILE: u32 = 9;
/// Come [`CHOOSE_FILE`], ma l'utente sceglie dove salvare un file.
pub const SAVE_FILE: u32 = 10;
/// Richiesta a un ingresso, senza dati: un canale verso la finestra di sistema con cui l'utente consegna una password.
/// Lo usa `applications/nova-password-choice`. Le risposte sono quelle di [`CHOOSE_FILE`].
pub const CHOOSE_PASSWORD: u32 = 12;
/// Richiesta al servizio, senza dati: i tempi delle immagini dalla richiesta precedente, di chiunque fosse.
pub const MEASURE: u32 = 4;

/// Richiesta al servizio, solo da chi avvia il sistema: l'aspetto per finestre e programmi. I dati sono le
/// preferenze dell'utente, nel formato di `services/nova-preferences`.
pub const STYLE: u32 = 5;
/// Richiesta al servizio, solo da chi avvia il sistema: come usare mouse, tasti e gesti. I dati hanno la forma di
/// `Gestures`, in `services/nova-preferences`. La risposta è come quella di [`STYLE`].
pub const GESTURES: u32 = 6;
/// Richiesta al servizio, solo da chi avvia il sistema, senza dati: mostra le finestre di chi usa il computer. Handle
/// facoltativi: [`LOCK_NEWS`] e [`MACHINE`]. La risposta è [`reply::STYLED`].
///
/// Il servizio parte con lo schermo bloccato, così dopo un'interruzione decide chi avvia il sistema.
pub const OPEN: u32 = 7;
/// Posto, tra gli handle di [`OPEN`], dell'evento che il servizio segnala quando l'utente blocca lo schermo. Senza, non può
/// bloccarlo.
pub const LOCK_NEWS: usize = 0;
/// Posto, tra gli handle di [`OPEN`], dell'intero computer, con il solo diritto di indicargli l'applicazione che l'utente
/// sta usando. Vale fino a [`LOCK`].
pub const MACHINE: usize = 1;
/// Richiesta al servizio, solo da chi avvia il sistema, senza dati: blocca lo schermo. Risponde come [`OPEN`].
pub const LOCK: u32 = 8;
/// Richiesta al servizio: la memoria della sessione sta finendo, i programmi liberino ciò che possono preparare di nuovo.
/// I dati sono un byte: 0 solo per chi non ha una finestra in vista, 1 per tutti. Non c'è una
/// risposta.
pub const FREE_MEMORY: u32 = 11;
/// Byte di [`STYLE`] e [`GESTURES`], al massimo.
pub const MAX_STYLE: usize = 1000;

/// Tipi delle risposte.
pub mod reply {
    /// Handle: il canale.
    pub const SHARED: u32 = 1;
    /// Troppi canali aperti.
    pub const FULL: u32 = 2;
    /// Il servizio grafico non esiste o è stato abbandonato.
    pub const UNAVAILABLE: u32 = 3;
    /// Dati: [`super::Timing`].
    pub const MEASURED: u32 = 4;
    /// L'aspetto, o l'uso dei gesti, è quello richiesto.
    pub const STYLED: u32 = 5;
    /// La richiesta non si può applicare: tutto resta com'era.
    pub const UNCHANGED: u32 = 6;
}

/// Quanto ha richiesto mostrare le immagini, dalla composizione alla consegna alla scheda. Quando il monitor le
/// mostri davvero non si sa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    pub images: u32,
    pub total: Duration,
    pub longest: Duration,
    /// Parte di [`Self::longest`] che precede i pixel: posto delle finestre e cornici.
    pub longest_preparation: Duration,
    /// Parte di [`Self::longest`] trascorsa in attesa della scheda.
    pub longest_delivery: Duration,
    /// Pixel ridisegnati nell'immagine più lenta: dicono se era lo schermo intero o solo una sua parte.
    pub longest_pixels: u64,
    /// Posto dell'immagine più lenta, da uno: dice se il ritardo arriva all'inizio di un movimento.
    pub longest_number: u32,
}

/// Un'immagine mostrata, per [`Timing::add`]. Il tempo che non è di preparazione o di consegna è servito ai pixel.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shown {
    pub duration: Duration,
    pub preparation: Duration,
    pub delivery: Duration,
    pub pixels: u64,
}

impl Timing {
    pub const LENGTH: usize = 48;

    pub fn add(&mut self, image: Shown) {
        self.images = self.images.saturating_add(1);
        self.total = self.total.saturating_add(image.duration);
        if image.duration > self.longest {
            self.longest = image.duration;
            self.longest_preparation = image.preparation;
            self.longest_delivery = image.delivery;
            self.longest_pixels = image.pixels;
            self.longest_number = self.images;
        }
    }

    #[must_use]
    pub fn average(&self) -> Duration {
        self.total.checked_div(self.images).unwrap_or_default()
    }

    #[must_use]
    pub fn encode(&self) -> [u8; Self::LENGTH] {
        let nanoseconds = |duration: Duration| {
            u64::try_from(duration.as_nanos())
                .unwrap_or(u64::MAX)
                .to_le_bytes()
        };
        let mut data = [0; Self::LENGTH];
        data[..4].copy_from_slice(&self.images.to_le_bytes());
        data[4..12].copy_from_slice(&nanoseconds(self.total));
        data[12..20].copy_from_slice(&nanoseconds(self.longest));
        data[20..28].copy_from_slice(&nanoseconds(self.longest_preparation));
        data[28..36].copy_from_slice(&nanoseconds(self.longest_delivery));
        data[36..44].copy_from_slice(&self.longest_pixels.to_le_bytes());
        data[44..].copy_from_slice(&self.longest_number.to_le_bytes());
        data
    }

    #[must_use]
    pub fn decode(data: &[u8]) -> Option<Self> {
        let (images, rest) = data.split_first_chunk()?;
        let (times, number) = rest.split_last_chunk()?;
        let ([total, longest, preparation, delivery, pixels], []) = times.as_chunks::<8>() else {
            return None;
        };
        let duration = |bytes: &[u8; 8]| Duration::from_nanos(u64::from_le_bytes(*bytes));
        Some(Self {
            images: u32::from_le_bytes(*images),
            total: duration(total),
            longest: duration(longest),
            longest_preparation: duration(preparation),
            longest_delivery: duration(delivery),
            longest_pixels: u64::from_le_bytes(*pixels),
            longest_number: u32::from_le_bytes(*number),
        })
    }
}

/// Ciò che un programma può fare oltre a mostrare finestre e usare i propri appunti.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// Leggere lo schermo intero, comprese le finestre degli altri.
    pub can_capture: bool,
    /// Leggere ciò che è stato copiato da altri programmi.
    pub can_paste: bool,
    /// È la scrivania: può aprire superfici fisse e conosce titolo e programma delle finestre di tutti.
    pub is_desktop: bool,
    /// Mostrare notifiche.
    pub can_notify: bool,
    /// È la schermata di accesso: l'unica a vedersi e a ricevere input finché lo schermo è bloccato. Può concederlo
    /// solo chi avvia il sistema.
    pub is_guard: bool,
    /// Le sue finestre sono terminali: lì Ctrl+V va al programma che ci gira dentro, e si incolla con Ctrl+Maiusc+V.
    pub is_terminal: bool,
}

impl Rights {
    fn encode(self) -> u8 {
        u8::from(self.can_capture)
            | u8::from(self.can_paste) << 1
            | u8::from(self.is_desktop) << 2
            | u8::from(self.can_notify) << 3
            | u8::from(self.is_guard) << 4
            | u8::from(self.is_terminal) << 5
    }

    fn decode(flags: u8) -> Option<Self> {
        (flags < 64).then_some(Self {
            can_capture: flags & 1 != 0,
            can_paste: flags & 2 != 0,
            is_desktop: flags & 4 != 0,
            can_notify: flags & 8 != 0,
            is_guard: flags & 16 != 0,
            is_terminal: flags & 32 != 0,
        })
    }
}

/// Programma a cui è destinato un canale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Program {
    /// Nome per l'utente. Lo stabilisce chi avvia il programma, non il programma.
    pub name: Title,
    pub rights: Rights,
    /// Permette alla scrivania di sapere di chi è una finestra. Zero se non è un'applicazione.
    pub number: u32,
    /// Identificativo dell'applicazione, verificato da chi la avvia: vi si legano le regole scelte dall'utente. Vuoto
    /// se non è un'applicazione.
    pub application: Title,
}

impl Program {
    /// Programma senza altri diritti.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: Title::new(name),
            rights: Rights::default(),
            number: 0,
            application: Title::new(""),
        }
    }
}

/// Che cosa può fare un canale.
#[expect(
    clippy::large_enum_variant,
    reason = "esiste solo per il tempo di una richiesta, e il protocollo non usa memoria dinamica"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Mostrare finestre, con [`crate::PROTOCOL`]. Per le applicazioni. Handle facoltativo: il processo dell'applicazione,
    /// senza alcun diritto su di esso, per sapere quale l'utente sta usando.
    Windows(Program),
    /// Creare altri canali, con questo protocollo. Per la sessione di un utente.
    Control,
}

impl Access {
    /// Restituisce il tipo della richiesta e la lunghezza dei dati, scritti all'inizio di `data`.
    pub fn encode(&self, data: &mut [u8; MAX_LENGTH]) -> (u32, usize) {
        match self {
            Self::Windows(Program {
                name,
                rights,
                number,
                application,
            }) => {
                let (name, application) = (name.as_bytes(), application.as_bytes());
                // Un identificativo valido è molto più corto.
                let application = &application[..application.len().min(MAX_IDENTIFIER)];
                let place = 6 + application.len();
                data[0] = rights.encode();
                data[1..5].copy_from_slice(&number.to_le_bytes());
                data[5] = application.len() as u8;
                data[6..place].copy_from_slice(application);
                data[place..place + name.len()].copy_from_slice(name);
                (1, place + name.len())
            }
            Self::Control => (2, 0),
        }
    }

    #[must_use]
    pub fn decode(kind: u32, data: &[u8]) -> Option<Self> {
        match (kind, data) {
            (1, [flags, a, b, c, d, length, texts @ ..]) => {
                let (application, name) = texts.split_at_checked((*length).into())?;
                if application.len() > MAX_IDENTIFIER {
                    return None;
                }
                Some(Self::Windows(Program {
                    name: Title::decode(name)?,
                    rights: Rights::decode(*flags)?,
                    number: u32::from_le_bytes([*a, *b, *c, *d]),
                    application: Title::decode(application)?,
                }))
            }
            (2, []) => Some(Self::Control),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_requests_are_accepted() {
        let longest = str::from_utf8(&[b'z'; Title::MAX_LENGTH]).unwrap();
        for name in ["", "Editor di testo", longest] {
            for flags in 0_u8..64 {
                let access = Access::Windows(Program {
                    name: Title::new(name),
                    rights: Rights {
                        can_capture: flags & 1 != 0,
                        can_paste: flags & 2 != 0,
                        is_desktop: flags & 4 != 0,
                        can_notify: flags & 8 != 0,
                        is_guard: flags & 16 != 0,
                        is_terminal: flags & 32 != 0,
                    },
                    number: u32::MAX - 1,
                    application: Title::new(&longest[..flags.into()]),
                });
                let mut data = [0; MAX_LENGTH];
                let (kind, length) = access.encode(&mut data);
                assert_eq!(Access::decode(kind, &data[..length]), Some(access));
            }
        }
        let (kind, length) = Access::Control.encode(&mut [0; MAX_LENGTH]);
        assert_eq!(Access::decode(kind, &[]), Some(Access::Control));
        assert_eq!(length, 0);
        // Diritti sconosciuti o assenti, nome ingannevole, dati di troppo.
        for (kind, data) in [
            (1, &[64, 0, 0, 0, 0, 0][..]),
            (1, &[0; 5]),
            (1, &[0, 0, 0, 0, 0, 2, b'a']),
            (1, "\0\0\0\0\0\0a\u{202e}b".as_bytes()),
            (2, &[0]),
            (0, &[]),
            (RENEW, &[]),
            (CHOOSE_FILE, &[]),
            (SAVE_FILE, &[]),
            (CHOOSE_PASSWORD, &[]),
            (MEASURE, &[]),
            (STYLE, &[]),
            (OPEN, &[]),
            (LOCK, &[]),
            (FREE_MEMORY, &[1]),
        ] {
            assert_eq!(Access::decode(kind, data), None, "{kind} {data:?}");
        }
    }

    #[test]
    fn times_are_summed() {
        let mut timing = Timing::default();
        assert_eq!(timing.average(), Duration::ZERO);
        for (times, pixels) in [([4, 1, 3], 10), ([9, 5, 2], 20), ([2, 0, 1], 30)] {
            let [duration, preparation, delivery] = times.map(Duration::from_millis);
            timing.add(Shown {
                duration,
                preparation,
                delivery,
                pixels,
            });
        }
        assert_eq!(timing.average(), Duration::from_millis(5));
        assert_eq!(timing.longest, Duration::from_millis(9));
        let parts = [timing.longest_preparation, timing.longest_delivery];
        assert_eq!(parts, [5, 2].map(Duration::from_millis));
        assert_eq!((timing.longest_pixels, timing.longest_number), (20, 2));
        let data = timing.encode();
        assert_eq!(Timing::decode(&data), Some(timing));
        assert_eq!(Timing::decode(&data[1..]), None);
        assert_eq!(Timing::decode(&[0; Timing::LENGTH + 1]), None);
    }
}
