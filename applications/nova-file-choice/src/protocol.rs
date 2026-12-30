//! Messaggi tra chi chiede un file e la finestra di sistema.

use alloc::string::String;
use alloc::vec::Vec;

/// Identifica il protocollo; i 16 bit bassi sono la versione.
pub(crate) const PROTOCOL: u32 = 0x4643_0001;
/// Il programma dice che file serve. Dati: [`Wanted`].
pub(crate) const OPEN: u32 = 1;
/// L'utente ha scelto. Dati: lunghezza su quattro byte e nome. Handle: una memoria con il contenuto.
pub(crate) const FILE: u32 = 2;
/// Il programma dà il file da salvare. Dati e handle come in [`FILE`], con il nome proposto.
pub(crate) const SAVE: u32 = 3;
/// Il file è salvato. Dati: il nome scelto.
pub(crate) const SAVED: u32 = 4;
/// Come [`OPEN`], per un file di qualunque grandezza, da ricevere a parti. Dati: [`Wanted`], di cui valgono le estensioni.
pub(crate) const OPEN_PARTS: u32 = 5;
/// L'utente ha scelto. Dati: lunghezza su otto byte e nome. Handle: la memoria di [`PART`] byte in cui arrivano le parti.
pub(crate) const PARTS: u32 = 6;
/// Il programma chiede la parte che comincia dopo i byte indicati, su otto byte.
pub(crate) const GET: u32 = 7;
/// La parte è nella memoria. Dati: la sua lunghezza su quattro byte.
pub(crate) const GOT: u32 = 8;
/// Come [`OPEN`], per un programma che può già usare i documenti e vuole sapere quale file usare. Dati: [`Wanted`], di cui valgono le estensioni.
pub(crate) const OPEN_PATH: u32 = 9;
/// Come sopra, per un file da creare. Dati: il nome proposto.
pub(crate) const SAVE_PATH: u32 = 10;
/// L'utente ha scelto. Dati: il percorso dalla cartella dei documenti.
pub(crate) const PATH: u32 = 11;
/// Come [`OPEN_PATH`], per una cartella dei documenti. Nessun dato.
pub(crate) const FOLDER_PATH: u32 = 12;
/// Byte di una parte, al massimo.
pub const PART: usize = 1 << 20;
/// Byte di un messaggio: un nome ne occupa al massimo 255, che diventano il triplo se non è in UTF-8.
pub(crate) const MAX_LENGTH: usize = 1024;
/// Byte di un file, al massimo.
pub const MAX_FILE: u32 = 64 << 20;
const MAX_NAME: usize = MAX_LENGTH - NUMBER;
/// Estensioni accettate insieme, e lunghezza di ognuna.
const MAX_ENDINGS: usize = 16;
const MAX_ENDING: usize = 16;

const NUMBER: usize = size_of::<u32>();
const LENGTH: usize = size_of::<u64>();

/// Che file serve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// Estensioni, minuscole e senza punto. Nessuna: va bene ogni file.
    endings: Vec<String>,
    /// Byte che il programma accetta.
    max_length: u32,
}

impl Wanted {
    /// `None` se un'estensione non contiene solo lettere minuscole e cifre, se sono troppe o se `max_length` è zero o
    /// supera [`MAX_FILE`].
    #[must_use]
    pub fn new(endings: &[&str], max_length: u32) -> Option<Self> {
        let is_valid = |ending: &&str| {
            (1..=MAX_ENDING).contains(&ending.len())
                && ending
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        };
        let is_accepted = endings.len() <= MAX_ENDINGS
            && endings.iter().all(is_valid)
            && (1..=MAX_FILE).contains(&max_length);
        is_accepted.then(|| Self {
            endings: endings.iter().map(|ending| (*ending).into()).collect(),
            max_length,
        })
    }

    /// Ogni file va bene.
    #[must_use]
    pub fn any() -> Self {
        Self {
            endings: Vec::new(),
            max_length: MAX_FILE,
        }
    }

    #[must_use]
    pub fn max_length(&self) -> u32 {
        self.max_length
    }

    pub fn endings(&self) -> impl Iterator<Item = &str> {
        self.endings.iter().map(String::as_str)
    }

    /// Vero se un file con questo nome può andare bene.
    #[must_use]
    pub fn accepts(&self, name: &str) -> bool {
        let ending = name.rsplit_once('.').map(|(_, ending)| ending);
        self.endings.is_empty()
            || ending.is_some_and(|ending| {
                self.endings()
                    .any(|accepted| accepted.eq_ignore_ascii_case(ending))
            })
    }

    /// Lunghezza su quattro byte, poi le estensioni separate da virgole.
    pub(crate) fn encode(&self, buffer: &mut [u8; MAX_LENGTH]) -> usize {
        buffer[..NUMBER].copy_from_slice(&self.max_length.to_le_bytes());
        let text = self.endings.join(",");
        let end = NUMBER + text.len();
        buffer[NUMBER..end].copy_from_slice(text.as_bytes());
        end
    }

    pub(crate) fn decode(data: &[u8]) -> Option<Self> {
        let (max_length, text) = data.split_first_chunk()?;
        let text = str::from_utf8(text).ok()?;
        let endings: Vec<_> = match text {
            "" => Vec::new(),
            text => text.split(',').take(MAX_ENDINGS + 1).collect(),
        };
        Self::new(&endings, u32::from_le_bytes(*max_length))
    }
}

pub(crate) fn encode_file(length: usize, name: &str, buffer: &mut [u8; MAX_LENGTH]) -> usize {
    buffer[..NUMBER].copy_from_slice(&(length as u32).to_le_bytes());
    let name = &name[..name.floor_char_boundary(MAX_NAME)];
    let end = NUMBER + name.len();
    buffer[NUMBER..end].copy_from_slice(name.as_bytes());
    end
}

pub(crate) fn decode_file(data: &[u8]) -> Option<(usize, &str)> {
    let (length, name) = data.split_first_chunk()?;
    let length = u32::from_le_bytes(*length);
    let name = str::from_utf8(name).ok()?;
    (length <= MAX_FILE && !name.is_empty()).then_some((length as usize, name))
}

pub(crate) fn encode_parts(length: u64, name: &str, buffer: &mut [u8; MAX_LENGTH]) -> usize {
    buffer[..LENGTH].copy_from_slice(&length.to_le_bytes());
    let name = &name[..name.floor_char_boundary(MAX_LENGTH - LENGTH)];
    let end = LENGTH + name.len();
    buffer[LENGTH..end].copy_from_slice(name.as_bytes());
    end
}

pub(crate) fn decode_parts(data: &[u8]) -> Option<(u64, &str)> {
    let (length, name) = data.split_first_chunk()?;
    let name = str::from_utf8(name).ok()?;
    (!name.is_empty()).then_some((u64::from_le_bytes(*length), name))
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn a_request_survives_the_round_trip() {
        let mut buffer = [0; MAX_LENGTH];
        for wanted in [
            Wanted::new(&[], 1),
            Wanted::new(&["wav"], MAX_FILE),
            Wanted::new(&["7z", "zip"], 10),
        ] {
            let wanted = wanted.unwrap();
            let length = wanted.encode(&mut buffer);
            assert_eq!(Wanted::decode(&buffer[..length]), Some(wanted));
        }
    }

    #[test]
    fn wrong_requests_are_refused() {
        for endings in [
            &["WAV"][..],
            &[""],
            &["tar.gz"],
            &["estensionetroppolunga"],
            &["a"; 17],
        ] {
            assert_eq!(Wanted::new(endings, 1), None);
        }
        assert_eq!(Wanted::new(&[], 0), None);
        assert_eq!(Wanted::new(&[], MAX_FILE + 1), None);
        for data in [
            &[][..],
            &[1, 0, 0],
            &[1, 0, 0, 0, b','],
            &[1, 0, 0, 0, 0xff],
            &[0; 4],
        ] {
            assert_eq!(Wanted::decode(data), None);
        }
        let mut data = vec![1, 0, 0, 0];
        data.extend("a,".repeat(300).bytes());
        assert_eq!(Wanted::decode(&data), None);
    }

    #[test]
    fn endings_ignore_case() {
        let wanted = Wanted::new(&["wav", "mp3"], 1).unwrap();
        assert!(wanted.accepts("campanello.WAV"));
        assert!(wanted.accepts("a.b.mp3"));
        for name in ["wav", "campanello.wav.txt", "campanello."] {
            assert!(!wanted.accepts(name), "{name}");
        }
        assert!(Wanted::new(&[], 1).unwrap().accepts("qualsiasi"));
    }

    #[test]
    fn a_file_survives_the_round_trip() {
        let mut buffer = [0; MAX_LENGTH];
        let length = encode_file(3, "è.wav", &mut buffer);
        assert_eq!(decode_file(&buffer[..length]), Some((3, "è.wav")));
        // Un nome non si interrompe a metà di una lettera.
        let length = encode_file(3, &"è".repeat(MAX_LENGTH), &mut buffer);
        let (_, name) = decode_file(&buffer[..length]).unwrap();
        assert_eq!(name.len(), MAX_NAME);
        assert_eq!(decode_file(&[1, 0, 0, 0]), None);
        let length = encode_parts(5 << 30, "è.nova", &mut buffer);
        assert_eq!(decode_parts(&buffer[..length]), Some((5 << 30, "è.nova")));
        assert_eq!(decode_parts(&[1; 7]), None);
        assert_eq!(decode_parts(&[1; 8]), None);
        assert_eq!(decode_file(&[0xff, 0xff, 0xff, 0xff, b'a']), None);
    }
}
