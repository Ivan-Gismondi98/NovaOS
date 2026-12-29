//! Accordo sulla password di WPA3 (SAE), sulla curva P-256. Vedere 802.11, capitolo 12.4.
//!
//! Chi ascolta non può provare le password per conto proprio: ogni tentativo richiede uno scambio con la rete. Dalla
//! password si ricava un punto della curva in due modi, quello diretto e quello più vecchio per tentativi. Il secondo
//! esegue sempre lo stesso numero di passi: la durata non dice nulla della password.

use core::fmt;

use p256::elliptic_curve::array::Array;
use p256::elliptic_curve::consts::U48;
use p256::elliptic_curve::group::Group;
use p256::elliptic_curve::ops::{Reduce, ReduceNonZero};
use p256::elliptic_curve::point::{AffineCoordinates, DecompressPoint};
use p256::elliptic_curve::subtle::{Choice, ConditionallySelectable, ConstantTimeEq};
use p256::elliptic_curve::{Field, PrimeField, PublicKey};
use p256::hash2curve::MapToCurve;
use p256::{AffinePoint, FieldBytes, NistP256, ProjectivePoint, Scalar};
use zeroize::{Zeroize, Zeroizing};

use crate::elements::Ssid;
use crate::frame::Address;
use crate::keys::{expand_sha256, sign_sha256};

/// Numero del gruppo P-256, l'unico che ogni rete WPA3 deve ammettere.
pub(crate) const GROUP: [u8; 2] = [19, 0];
/// Un numero e le due coordinate di un punto.
pub(crate) const COMMITMENT: usize = 32 + 64;
/// Numero di invio e codice.
pub(crate) const CONFIRMATION: usize = 2 + 32;
/// Tentativi del modo più vecchio. Con meno di 40 la password si potrebbe indovinare dalla durata; che nessuno riesca
/// ha una probabilità su mille miliardi.
const ROUNDS: u8 = 40;

type FieldElement = <NistP256 as MapToCurve>::FieldElement;

/// Punto segreto che dipende da nome della rete e password.
#[derive(Clone)]
pub(crate) struct Secret(AffinePoint);

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(nascosto)")
    }
}

impl Secret {
    /// Il modo diretto. Il risultato vale per tutta la rete.
    pub(crate) fn new(ssid: &Ssid, password: &[u8]) -> Self {
        let seed = Zeroizing::new(sign_sha256(ssid.as_bytes(), &[password]));
        let point = |label: &[u8]| {
            // HKDF-Expand, RFC 5869, per 48 byte.
            let first = Zeroizing::new(sign_sha256(&*seed, &[label, &[1]]));
            let second = Zeroizing::new(sign_sha256(&*seed, &[&*first, label, &[2]]));
            let mut wide = Zeroizing::new([0; 48]);
            wide[..32].copy_from_slice(&*first);
            wide[32..].copy_from_slice(&second[..16]);
            NistP256::map_to_curve(FieldElement::reduce(&Array(*wide)))
        };
        let sum = point(b"SAE Hash to Element u1 P1") + point(b"SAE Hash to Element u2 P2");
        Self(sum.to_affine())
    }

    /// Il punto per due indirizzi.
    fn bind(&self, addresses: &[u8; 12]) -> ProjectivePoint {
        let value = Zeroizing::new(sign_sha256(&[0; 32], &[addresses]));
        let factor = Zeroizing::new(<Scalar as ReduceNonZero<FieldBytes>>::reduce_nonzero(
            &Array(*value),
        ));
        ProjectivePoint::from(self.0) * *factor
    }
}

/// Il modo più vecchio: il primo valore che è l'ascissa di un punto.
fn hunt(addresses: &[u8; 12], password: &[u8]) -> ProjectivePoint {
    let mut found = Choice::from(0);
    let mut result = AffinePoint::GENERATOR;
    for counter in 1..=ROUNDS {
        let seed = Zeroizing::new(sign_sha256(addresses, &[password, &[counter]]));
        let mut value = Zeroizing::new([0; 32]);
        expand_sha256(&*seed, b"SAE Hunting and Pecking", &FIELD, &mut *value);
        let is_odd = Choice::from(seed[31] & 1);
        let candidate = AffinePoint::decompress(&Array(*value), is_odd);
        let is_point: Choice = candidate.is_some();
        let point = candidate.unwrap_or(AffinePoint::GENERATOR);
        result.conditional_assign(&point, is_point & !found);
        found |= is_point;
    }
    result.into()
}

/// Il numero primo su cui è definita la curva.
const FIELD: [u8; 32] = [
    0xff, 0xff, 0xff, 0xff, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff,
    0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff,
];

/// Come ricavare il punto.
pub(crate) enum Password<'a> {
    Direct(&'a Secret),
    Hunted(&'a [u8]),
}

/// Uno scambio con un punto di accesso, dalla parte di chi si collega.
pub(crate) struct Exchange {
    base: ProjectivePoint,
    random: Scalar,
    own: [u8; COMMITMENT],
    agreed: Option<Agreed>,
}

struct Agreed {
    confirmation: Zeroizing<[u8; 32]>,
    other: [u8; COMMITMENT],
    master: Zeroizing<[u8; 32]>,
    sent: u16,
}

impl Drop for Exchange {
    fn drop(&mut self) {
        self.base.zeroize();
        self.random.zeroize();
    }
}

impl Exchange {
    /// `random` sono 96 byte casuali, mai usati prima. `None` se per caso danno valori non ammessi: non succede mai.
    pub(crate) fn new(
        password: &Password<'_>,
        [first, second]: [Address; 2],
        random: &[u8; 96],
    ) -> Option<Self> {
        let mut addresses = [0; 12];
        addresses[..6].copy_from_slice(&first.max(second).0);
        addresses[6..].copy_from_slice(&first.min(second).0);
        let base = match password {
            Password::Direct(secret) => secret.bind(&addresses),
            Password::Hunted(password) => hunt(&addresses, password),
        };
        let number = |at: usize| {
            let mut wide = Zeroizing::new([0; 48]);
            wide.copy_from_slice(&random[at..at + 48]);
            <Scalar as Reduce<Array<u8, U48>>>::reduce(&Array(*wide))
        };
        let (random, mask) = (number(0), Zeroizing::new(number(48)));
        let sum = random + *mask;
        if !is_allowed(&random) || !is_allowed(&mask) || !is_allowed(&sum) {
            return None;
        }
        let element = -(base * *mask);
        Some(Self {
            base,
            random,
            own: encode(&sum, &element),
            agreed: None,
        })
    }

    /// Numero e punto da inviare.
    pub(crate) fn commitment(&self) -> &[u8; COMMITMENT] {
        &self.own
    }

    /// Numero e punto della rete. Falso se non sono ammessi; la password non è ancora verificata.
    pub(crate) fn agree(&mut self, other: &[u8; COMMITMENT]) -> bool {
        // Rimandare indietro ciò che si è ricevuto non deve funzionare.
        let Some((scalar, element)) = decode(other).filter(|_| *other != self.own) else {
            return false;
        };
        let shared = (self.base * scalar + element) * self.random;
        if shared.is_identity().into() {
            return false;
        }
        let secret = Zeroizing::new(shared.to_affine().x());
        let seed = Zeroizing::new(sign_sha256(&[0; 32], &[&secret[..]]));
        let own = decode_scalar(&self.own).unwrap_or(Scalar::ZERO);
        let mut keys = Zeroizing::new([0; 64]);
        expand_sha256(
            &*seed,
            b"SAE KCK and PMK",
            &(own + scalar).to_repr(),
            &mut *keys,
        );
        let part = |at: usize| {
            let mut key = Zeroizing::new([0; 32]);
            key.copy_from_slice(&keys[at..at + 32]);
            key
        };
        self.agreed = Some(Agreed {
            confirmation: part(0),
            other: *other,
            master: part(32),
            sent: 0,
        });
        true
    }

    pub(crate) fn has_agreed(&self) -> bool {
        self.agreed.is_some()
    }

    /// Dimostra di conoscere la password. Ogni invio ha un numero diverso.
    pub(crate) fn confirm(&mut self) -> Option<[u8; CONFIRMATION]> {
        let agreed = self.agreed.as_mut()?;
        agreed.sent = agreed.sent.checked_add(1)?;
        let sent = agreed.sent.to_le_bytes();
        let code = sign_sha256(&*agreed.confirmation, &[&sent, &self.own, &agreed.other]);
        let mut bytes = [0; CONFIRMATION];
        bytes[..2].copy_from_slice(&sent);
        bytes[2..].copy_from_slice(&code);
        Some(bytes)
    }

    /// La chiave principale, se la rete dimostra di conoscere la password.
    pub(crate) fn verify(&self, bytes: &[u8; CONFIRMATION]) -> Option<Zeroizing<[u8; 32]>> {
        let agreed = self.agreed.as_ref()?;
        let (sent, code) = bytes.split_at(2);
        let expected = sign_sha256(&*agreed.confirmation, &[sent, &agreed.other, &self.own]);
        bool::from(expected.ct_eq(code)).then(|| agreed.master.clone())
    }
}

/// Zero e uno renderebbero prevedibile il risultato.
fn is_allowed(scalar: &Scalar) -> bool {
    !bool::from(scalar.is_zero() | scalar.ct_eq(&Scalar::ONE))
}

fn encode(scalar: &Scalar, element: &ProjectivePoint) -> [u8; COMMITMENT] {
    let element = element.to_affine();
    let mut bytes = [0; COMMITMENT];
    bytes[..32].copy_from_slice(&scalar.to_repr());
    bytes[32..64].copy_from_slice(&element.x());
    bytes[64..].copy_from_slice(&element.y());
    bytes
}

fn decode_scalar(bytes: &[u8; COMMITMENT]) -> Option<Scalar> {
    let bytes: [u8; 32] = *bytes.first_chunk()?;
    let scalar: Option<Scalar> = Scalar::from_repr(Array(bytes)).into();
    scalar.filter(is_allowed)
}

/// Il punto deve appartenere alla curva: altri rivelerebbero la password poco alla volta.
fn decode(bytes: &[u8; COMMITMENT]) -> Option<(Scalar, ProjectivePoint)> {
    let mut element = [4; 65];
    element[1..].copy_from_slice(&bytes[32..]);
    let element = PublicKey::<NistP256>::from_sec1_bytes(&element).ok()?;
    Some((decode_scalar(bytes)?, element.to_projective()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex<const LENGTH: usize>(text: &str) -> [u8; LENGTH] {
        let digits: Vec<_> = text.chars().filter_map(|it| it.to_digit(16)).collect();
        assert_eq!(digits.len(), 2 * LENGTH);
        core::array::from_fn(|at| (digits[2 * at] << 4 | digits[2 * at + 1]) as u8)
    }

    /// Norma 802.11-2020, allegato J.10.
    #[test]
    fn the_exchange_gives_the_published_values() {
        let addresses = ["4d3f2fffe387", "a5d8aa958e3c"].map(|text| Address(hex(text)));
        let mut random = [0; 96];
        random[16..48].copy_from_slice(&hex::<32>(
            "992465fd3daa3c60aa6565b7f62a2a7f2e12dd12f198faf4fbed89d7ff1ace94",
        ));
        random[64..].copy_from_slice(&hex::<32>(
            "9507a90f777a044d6a0830b91ea3d5dd70bece44e1acffb86983b5e1bf9fb322",
        ));
        let password = Password::Hunted(b"mekmitasdigoat");
        let mut exchange = Exchange::new(&password, addresses, &random).unwrap();
        let expected = hex(
            "2e2c0f0db52440ad146d967114ce005ce1eab0aa2c2e5c2871b774f6c2575c65d5ad9e00829707aa\
             36ba8b859738fc961d08243505f47c035376d7ac4bc8d7b95083bf43827d0fc31ed778dd3671fd21\
             a46d1091d64b6f9a1e1272621325dbe1",
        );
        assert_eq!(*exchange.commitment(), expected);
        let other = hex(
            "591b96f3397fb945100848e7b550543b6720d88337ee93fc49fd6df7e08b5223e71b9bb048d3873f\
             20556953a96c91536fd8ee6ca9b4a68a148b056a909be03e83ae208f60f8ef5537858074db066870\
             32399862999b511e0a1552a5fea317c2",
        );
        assert!(exchange.agree(&other));
        let agreed = exchange.agreed.as_ref().unwrap();
        let expected = hex("1e733f6d9bd53256287304338831b09a39406d121017073a5c30db36f36cb81a");
        assert_eq!(*agreed.confirmation, expected);
        let expected = hex("4e4dfab1a2dd8ac1a91790f953faaa452ae5c6873ab75b63605ba663f8a7fe59");
        assert_eq!(*agreed.master, expected);
    }

    /// Come sopra, per il modo diretto. La password comprende un identificatore, che NOVA OS non usa.
    #[test]
    fn the_direct_point_is_the_published_one() {
        let ssid = Ssid::new(b"byteme").unwrap();
        let secret = Secret::new(&ssid, b"mekmitasdigoatpsk4internet");
        let point = secret.bind(&hex("000b6bd9024600095b66ec1e")).to_affine();
        let x: [u8; 32] = hex("c93049b9e64000f848201649e999f2b5c22dea69b5632c9df4d633b8aa1f6c1e");
        let y: [u8; 32] = hex("73634e94b53d82e7383a8d258199d9dc1a5ee8269d060382ccbf33e614ff59a0");
        assert_eq!(
            (point.x().as_slice(), point.y().as_slice()),
            (&x[..], &y[..])
        );
    }

    fn pair(passwords: [&[u8]; 2]) -> [Exchange; 2] {
        let addresses = [Address([2; 6]), Address([4; 6])];
        let new = |at: usize| {
            Exchange::new(
                &Password::Hunted(passwords[at]),
                addresses,
                &[at as u8 + 7; 96],
            )
        };
        let [mut left, mut right] = [new(0).unwrap(), new(1).unwrap()];
        assert!(left.agree(&{ right.own }) && right.agree(&{ left.own }));
        [left, right]
    }

    #[test]
    fn only_the_same_password_is_confirmed() {
        let [mut left, mut right] = pair([b"buongiorno", b"buongiorno"]);
        let proof = left.confirm().unwrap();
        let master = right.verify(&proof).unwrap();
        assert!(left.verify(&right.confirm().unwrap()) == Some(master));
        // Ogni conferma vale in una sola direzione, ed è diversa dalla precedente.
        assert!(left.verify(&proof).is_none());
        assert_ne!(left.confirm().unwrap(), proof);

        let [mut left, right] = pair([b"buongiorno", b"buonanotte"]);
        assert!(right.verify(&left.confirm().unwrap()).is_none());
    }

    #[test]
    fn bad_commitments_are_refused() {
        let [mut left, right] = pair([b"buongiorno", b"buongiorno"]);
        assert!(!left.agree(&{ left.own }), "lo stesso messaggio");
        let changed = |at: core::ops::Range<usize>, value: &[u8]| {
            let mut bytes = right.own;
            bytes[at].copy_from_slice(value);
            bytes
        };
        let mut one = [0; 32];
        one[31] = 1;
        for bad in [
            changed(0..32, &[0; 32]),
            changed(0..32, &one),
            changed(0..32, &[0xff; 32]),
            changed(32..64, &one),
            changed(32..96, &[0; 64]),
            changed(64..96, &[0xff; 32]),
        ] {
            assert!(!left.agree(&bad));
        }
    }
}
