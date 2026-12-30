//! Pacchetti di NOVA OS: un solo file firmato che contiene un'applicazione.
//!
//! | Byte | Contenuto |
//! |---|---|
//! | 8 | [`MAGIC`], che comprende la versione del formato |
//! | 4 + 4 | Byte del manifesto e dell'elenco, in little endian |
//! | 32 | Chiave pubblica di chi firma |
//! | | Manifesto, poi elenco dei file con lunghezza e impronta SHA-256 di ognuno |
//! | 64 | Firma Ed25519 di tutto ciò che precede |
//! | | Contenuto dei file, nell'ordine dell'elenco |
//!
//! La parte fino alla firma, l'intestazione, si controlla prima di leggere il resto. I contenuti si
//! confrontano con l'elenco man mano che si leggono: anche un pacchetto grande occupa poca memoria.
//!
//! La firma dimostra che il pacchetto viene da chi possiede la chiave, non che sia affidabile: se fidarsi
//! di una chiave lo decide chi installa.

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

mod files;
mod succession;

use alloc::vec::Vec;
use core::fmt;

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use nova_app_manifest::Manifest;
use sha2::{Digest, Sha256};

pub use files::{
    FONT, FONT_LICENSE, File, MAX_FILES, MAX_FONT, MAX_VOCABULARY, MODEL, MODEL_LICENSE,
    VOCABULARY, is_valid_path,
};
pub use succession::{Author, hand_over, is_successor};

/// Inizio di ogni pacchetto. L'ultimo byte è la versione del formato.
pub const MAGIC: [u8; 8] = *b"NOVAPKG\x01";
/// Byte che bastano a [`head_length`].
pub const PREFIX: usize = 16;
/// Byte dell'elenco dei file. Con il resto sta in 2 MiB, la memoria con cui il servizio dei pacchetti lo riceve.
const MAX_LIST: usize = (2 << 20) - (64 << 10);
const KEY: usize = 32;
/// Byte di una firma.
pub const SIGNATURE: usize = 64;
/// Byte dell'intestazione più lunga.
pub const MAX_HEAD: usize = PREFIX + KEY + nova_app_manifest::MAX_LENGTH + MAX_LIST + SIGNATURE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Non è un pacchetto, o il formato è più recente di questo programma.
    Format,
    /// I dati finiscono prima del previsto, o ce ne sono in più.
    Length,
    /// La firma non corrisponde: il pacchetto è stato alterato.
    Signature,
    Manifest(nova_app_manifest::Error),
    /// Elenco dei file errato, o con un percorso non ammesso.
    Files,
    /// Una chiave precedente non ha autorizzato quella successiva.
    Succession,
}

/// Chiave pubblica: identifica chi firma i pacchetti.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PublicKey(pub [u8; KEY]);

impl PublicKey {
    /// Legge la forma scritta da [`fmt::Display`].
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        nova_app_manifest::digits(text).map(Self)
    }

    /// Controlla la firma di un messaggio, fatta con [`SecretKey::sign`].
    #[must_use]
    pub fn verify(&self, message: &[u8], signature: &[u8; SIGNATURE]) -> bool {
        // La variante severa rifiuta le chiavi e le firme che più chiavi potrebbero avere in comune.
        VerifyingKey::from_bytes(&self.0)
            .and_then(|key| key.verify_strict(message, &Signature::from_bytes(signature)))
            .is_ok()
    }
}

/// 64 cifre esadecimali.
impl fmt::Display for PublicKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0
            .iter()
            .try_for_each(|byte| write!(formatter, "{byte:02x}"))
    }
}

/// Chiave con cui si firma. Va conservata al sicuro: chi la possiede può pubblicare aggiornamenti.
pub struct SecretKey(SigningKey);

impl SecretKey {
    /// I byte devono essere casuali e segreti.
    #[must_use]
    pub fn new(bytes: &[u8; KEY]) -> Self {
        Self(SigningKey::from_bytes(bytes))
    }

    #[must_use]
    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key().to_bytes())
    }

    /// Firma un messaggio, che deve cominciare con un testo diverso per ogni uso: così la firma di un
    /// pacchetto, che comincia con [`MAGIC`], non vale per altro.
    #[must_use]
    pub fn sign(&self, message: &[u8]) -> [u8; SIGNATURE] {
        self.0.sign(message).to_bytes()
    }
}

/// Impronta di un contenuto, calcolata un pezzo alla volta.
#[derive(Clone, Default)]
pub struct Fingerprint(Sha256);

impl Fingerprint {
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    #[must_use]
    pub fn finish(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

/// Intestazione di un pacchetto con la firma corretta.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Package {
    pub key: PublicKey,
    pub manifest: Manifest,
    /// Testo da cui viene [`Self::manifest`], da conservare con l'applicazione.
    pub manifest_text: alloc::string::String,
    pub files: Vec<File>,
}

impl Package {
    /// Controlla un'intestazione intera, lunga quanto indica [`head_length`].
    pub fn parse(head: &[u8]) -> Result<Self, Error> {
        let prefix = head.first_chunk().ok_or(Error::Length)?;
        let (manifest_length, _) = lengths(prefix)?;
        if head.len() != head_length(prefix)? {
            return Err(Error::Length);
        }
        let (signed, signature) = head.split_last_chunk::<SIGNATURE>().ok_or(Error::Length)?;
        let (key, rest) = signed[PREFIX..]
            .split_first_chunk::<KEY>()
            .ok_or(Error::Length)?;
        let key = PublicKey(*key);
        if !key.verify(signed, signature) {
            return Err(Error::Signature);
        }
        let (text, list) = rest.split_at(manifest_length);
        let text = str::from_utf8(text).map_err(|_| Error::Format)?;
        let manifest = Manifest::parse(text).map_err(Error::Manifest)?;
        if !succession::are_valid(&manifest, &key, 0) {
            return Err(Error::Succession);
        }
        let files = files::decode(list).ok_or(Error::Files)?;
        if !files::fit(manifest.kind, &files) {
            return Err(Error::Files);
        }
        Ok(Self {
            key,
            manifest,
            manifest_text: text.into(),
            files,
        })
    }

    /// Byte dei contenuti, dopo l'intestazione.
    #[must_use]
    pub fn content_length(&self) -> u64 {
        // Non supera il limite controllato da `files::decode`.
        self.files.iter().map(|file| file.length).sum()
    }
}

/// Byte dell'intestazione, firma compresa. I limiti valgono anche prima di conoscere la firma, così un
/// file alterato non fa occupare troppa memoria.
pub fn head_length(prefix: &[u8; PREFIX]) -> Result<usize, Error> {
    let (manifest, list) = lengths(prefix)?;
    Ok(PREFIX + KEY + manifest + list + SIGNATURE)
}

fn lengths(prefix: &[u8; PREFIX]) -> Result<(usize, usize), Error> {
    let (magic, rest) = prefix.split_at(MAGIC.len());
    if magic != MAGIC {
        return Err(Error::Format);
    }
    let number =
        |at: usize| u32::from_le_bytes([rest[at], rest[at + 1], rest[at + 2], rest[at + 3]]);
    let (manifest, list) = (number(0) as usize, number(4) as usize);
    if manifest > nova_app_manifest::MAX_LENGTH || list > MAX_LIST {
        return Err(Error::Length);
    }
    Ok((manifest, list))
}

/// Crea l'intestazione di un pacchetto. I contenuti vanno aggiunti di seguito, nell'ordine di `files`, che
/// qui vengono ordinati per percorso.
pub fn build(manifest: &str, files: &mut [File], key: &SecretKey) -> Result<Vec<u8>, Error> {
    let parsed = Manifest::parse(manifest).map_err(Error::Manifest)?;
    if !succession::are_valid(&parsed, &key.public(), 0) {
        return Err(Error::Succession);
    }
    files.sort_by(|one, other| one.path.cmp(&other.path));
    let list = files::encode(files).ok_or(Error::Files)?;
    if list.len() > MAX_LIST || !files::fit(parsed.kind, files) {
        return Err(Error::Files);
    }
    let mut head = Vec::from(MAGIC);
    // Entrambi già sotto i limiti.
    head.extend((manifest.len() as u32).to_le_bytes());
    head.extend((list.len() as u32).to_le_bytes());
    head.extend(key.public().0);
    head.extend(manifest.as_bytes());
    head.extend(list);
    let signature = key.sign(&head);
    head.extend(signature);
    Ok(head)
}
