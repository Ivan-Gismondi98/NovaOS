//! La parte leggibile dell'intestazione, in JSON.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use base64ct::{Base64, Encoding};
use nova_vfs::SECTOR;
use serde_json::{Value, json};

use crate::Error;
use crate::header::{BINARY, LENGTH, SMALLEST};
use crate::keys::{Cost, Derivation, HASH, KEY, SPLIT, STRIPES};

const ENCRYPTION: &str = "aes-xts-plain64";
/// Chiavi che si provano, al massimo: ognuna può costare un secondo. È il limite di LUKS2.
const MAX_SLOTS: usize = 32;

/// Posto di una chiave dei dati cifrata.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) number: u32,
    /// Byte dall'inizio del volume.
    pub(crate) offset: u64,
    pub(crate) length: u64,
    pub(crate) derivation: Derivation,
}

/// Permette di riconoscere la chiave dei dati.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Fingerprint {
    pub(crate) iterations: u32,
    pub(crate) salt: Vec<u8>,
    pub(crate) hash: Vec<u8>,
}

/// Dove sono i dati, in byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) offset: u64,
    /// `None` se arrivano alla fine del volume.
    pub(crate) length: Option<u64>,
    /// Settore da cui comincia il conto della cifratura.
    pub(crate) first: u64,
    /// Byte cifrati insieme.
    pub(crate) block: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Metadata {
    pub(crate) slots: Vec<Slot>,
    pub(crate) fingerprint: Fingerprint,
    pub(crate) segment: Segment,
}

impl Metadata {
    pub(crate) fn parse(text: &[u8]) -> Result<Self, Error> {
        let root: Value = serde_json::from_slice(text).map_err(|_| Error::Damaged)?;
        // Chi non conosce una caratteristica obbligatoria non deve toccare il volume.
        let required = &root["config"]["requirements"]["mandatory"];
        if required.as_array().is_some_and(|list| !list.is_empty()) {
            return Err(Error::Unsupported);
        }
        let segments = root["segments"].as_object().ok_or(Error::Damaged)?;
        let mut segments = segments.iter();
        let (Some((name, segment)), None) = (segments.next(), segments.next()) else {
            return Err(Error::Unsupported);
        };
        let fingerprint = objects(&root, "digests")?
            .find(|(_, digest)| contains(&digest["segments"], name))
            .map(|(_, digest)| digest)
            .ok_or(Error::Damaged)?;

        let mut slots = Vec::new();
        for (number, slot) in objects(&root, "keyslots")? {
            // Quelle di un altro segmento, o che l'utente ha chiesto di non usare.
            let is_usable = contains(&fingerprint["keyslots"], number) && slot["priority"] != 0;
            if is_usable && let Some(slot) = parse_slot(number, slot) {
                slots.push(slot);
            }
        }
        slots.sort_by_key(|slot| slot.number);
        slots.truncate(MAX_SLOTS);
        if slots.is_empty() {
            return Err(Error::Unsupported);
        }
        Ok(Self {
            slots,
            fingerprint: parse_fingerprint(fingerprint)?,
            segment: parse_segment(segment)?,
        })
    }

    /// Per i volumi creati qui.
    pub(crate) fn text(&self) -> String {
        self.write((SMALLEST - BINARY) as u64, LENGTH - 2 * SMALLEST as u64)
    }

    /// `json` e `keys` sono i byte riservati a questo testo e alle chiavi.
    fn write(&self, json: u64, keys: u64) -> String {
        let mut slots = json!({});
        let mut numbers = Vec::new();
        for slot in &self.slots {
            let number = slot.number.to_string();
            slots[&number] = json!({
                "type": "luks2",
                "key_size": KEY,
                "af": { "type": "luks1", "stripes": STRIPES, "hash": "sha256" },
                "area": {
                    "type": "raw",
                    "offset": slot.offset.to_string(),
                    "size": slot.length.to_string(),
                    "encryption": ENCRYPTION,
                    "key_size": KEY,
                },
                "kdf": write_derivation(&slot.derivation),
            });
            numbers.push(number);
        }
        let length = self.segment.length;
        let length = length.map_or_else(|| "dynamic".into(), |length| length.to_string());
        json!({
            "keyslots": slots,
            "tokens": {},
            "segments": { "0": {
                "type": "crypt",
                "offset": self.segment.offset.to_string(),
                "size": length,
                "iv_tweak": self.segment.first.to_string(),
                "encryption": ENCRYPTION,
                "sector_size": self.segment.block,
            } },
            "digests": { "0": {
                "type": "pbkdf2",
                "keyslots": numbers,
                "segments": ["0"],
                "hash": "sha256",
                "iterations": self.fingerprint.iterations,
                "salt": Base64::encode_string(&self.fingerprint.salt),
                "digest": Base64::encode_string(&self.fingerprint.hash),
            } },
            "config": { "json_size": json.to_string(), "keyslots_size": keys.to_string() },
        })
        .to_string()
    }
}

/// `None` se è di un tipo che qui non si sa aprire: un'altra chiave può andare bene.
fn parse_slot(number: &str, slot: &Value) -> Option<Slot> {
    let (split, area, derivation) = (&slot["af"], &slot["area"], &slot["kdf"]);
    let is_known = slot["type"] == "luks2"
        && slot["key_size"] == KEY
        && split["type"] == "luks1"
        && split["stripes"] == STRIPES
        && split["hash"] == "sha256"
        && area["type"] == "raw"
        && area["encryption"] == ENCRYPTION
        && area["key_size"] == KEY;
    let salt = decode(&derivation["salt"])?;
    let derivation = match derivation["type"].as_str()? {
        kind @ ("argon2id" | "argon2i") => Derivation::Argon2 {
            is_hybrid: kind == "argon2id",
            cost: Cost {
                memory: small(&derivation["memory"])?,
                passes: small(&derivation["time"])?,
            },
            lanes: small(&derivation["cpus"])?,
            salt,
        },
        "pbkdf2" if derivation["hash"] == "sha256" => Derivation::Pbkdf2 {
            iterations: small(&derivation["iterations"])?,
            salt,
        },
        _ => return None,
    };
    let slot = Slot {
        number: number.parse().ok()?,
        offset: large(&area["offset"])?,
        length: large(&area["size"])?,
        derivation,
    };
    let is_aligned = slot.offset.is_multiple_of(SECTOR as u64);
    (is_known && is_aligned && slot.length >= SPLIT as u64).then_some(slot)
}

fn write_derivation(derivation: &Derivation) -> Value {
    match derivation {
        Derivation::Argon2 {
            is_hybrid,
            cost,
            lanes,
            salt,
        } => json!({
            "type": if *is_hybrid { "argon2id" } else { "argon2i" },
            "time": cost.passes,
            "memory": cost.memory,
            "cpus": lanes,
            "salt": Base64::encode_string(salt),
        }),
        Derivation::Pbkdf2 { iterations, salt } => json!({
            "type": "pbkdf2",
            "hash": "sha256",
            "iterations": iterations,
            "salt": Base64::encode_string(salt),
        }),
    }
}

fn parse_fingerprint(digest: &Value) -> Result<Fingerprint, Error> {
    if digest["type"] != "pbkdf2" || digest["hash"] != "sha256" {
        return Err(Error::Unsupported);
    }
    let hash = decode(&digest["digest"]).filter(|hash| hash.len() == HASH);
    Ok(Fingerprint {
        iterations: small(&digest["iterations"]).ok_or(Error::Damaged)?,
        salt: decode(&digest["salt"]).ok_or(Error::Damaged)?,
        hash: hash.ok_or(Error::Damaged)?,
    })
}

fn parse_segment(segment: &Value) -> Result<Segment, Error> {
    let is_known = segment["type"] == "crypt"
        && segment["encryption"] == ENCRYPTION
        // Dati autenticati, o conversione interrotta.
        && segment["integrity"].is_null()
        && segment["flags"].as_array().is_none_or(Vec::is_empty);
    if !is_known {
        return Err(Error::Unsupported);
    }
    let block = small(&segment["sector_size"]).ok_or(Error::Damaged)?;
    let length = match segment["size"].as_str() {
        Some("dynamic") => None,
        _ => Some(large(&segment["size"]).ok_or(Error::Damaged)?),
    };
    let segment = Segment {
        offset: large(&segment["offset"]).ok_or(Error::Damaged)?,
        length,
        first: large(&segment["iv_tweak"]).ok_or(Error::Damaged)?,
        block,
    };
    let is_valid = matches!(block, 512 | 1024 | 2048 | 4096)
        && segment.offset.is_multiple_of(block.into())
        && length.is_none_or(|length| length.is_multiple_of(block.into()));
    is_valid.then_some(segment).ok_or(Error::Damaged)
}

fn objects<'a>(
    root: &'a Value,
    name: &str,
) -> Result<impl Iterator<Item = (&'a str, &'a Value)>, Error> {
    let objects = root[name].as_object().ok_or(Error::Damaged)?;
    Ok(objects.iter().map(|(name, value)| (name.as_str(), value)))
}

fn contains(list: &Value, name: &str) -> bool {
    let list = list.as_array();
    list.is_some_and(|list| list.iter().any(|item| item == name))
}

fn small(value: &Value) -> Option<u32> {
    value.as_u64()?.try_into().ok()
}

/// LUKS2 scrive come testo i numeri che possono superare 53 bit.
fn large(value: &Value) -> Option<u64> {
    value.as_str()?.parse().ok()
}

fn decode(value: &Value) -> Option<Vec<u8>> {
    Base64::decode_vec(value.as_str()?).ok()
}

/// Nome del volume nella forma consueta, da byte casuali.
pub(crate) fn identifier(mut random: [u8; 16]) -> String {
    random[6] = random[6] & 0x0f | 0x40;
    random[8] = random[8] & 0x3f | 0x80;
    let number = u128::from_be_bytes(random);
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        number >> 96,
        number >> 80 & 0xffff,
        number >> 64 & 0xffff,
        number >> 48 & 0xffff,
        number & 0xffff_ffff_ffff
    )
}
