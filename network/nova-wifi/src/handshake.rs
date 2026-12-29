//! Accordo sulle chiavi, dalla parte di chi si collega. Vedere 802.11, capitoli 12.7.6 e 12.7.7.

use aes_kw::KwAes128;
use aes_kw::cipher::KeyInit;
use zeroize::Zeroizing;

use crate::elements::{Agreement, Elements, RSN, RSN_EXTENSION, VENDOR};
use crate::frame::Address;
use crate::key_message::{
    ENCRYPTED, INSTALL, KeyMessage, NEEDS_ANSWER, PAIRWISE, SECURE, SIGNED, build,
};
use crate::keys::SessionKeys;

/// La chiave dei messaggi a più destinatari, tra gli elementi cifrati.
const GROUP_KEY: [u8; 4] = [0x00, 0x0f, 0xac, 1];
/// Quella dei messaggi di controllo a più destinatari.
const CONTROL_KEY: [u8; 4] = [0x00, 0x0f, 0xac, 9];

pub(crate) struct Handshake {
    pub(crate) agreement: Agreement,
    /// Chiave principale. Con WPA3 si conosce solo dopo lo scambio sulla password.
    pub(crate) master: Zeroizing<[u8; 32]>,
    /// Si proteggono anche i messaggi di controllo.
    pub(crate) protects: bool,
    pub(crate) own: Address,
    pub(crate) access_point: Address,
    /// Gli elementi della sicurezza inviati con la richiesta di entrare.
    pub(crate) request: Vec<u8>,
    /// Quello annunciato dalla rete, senza numero e lunghezza.
    pub(crate) announced: Vec<u8>,
    /// Come sopra, per le altre caratteristiche della sicurezza.
    pub(crate) extension: Option<Vec<u8>>,
    /// Numero casuale di questo collegamento.
    pub(crate) nonce: [u8; 32],
    pub(crate) keys: Option<SessionKeys>,
    /// Ultimo contatore di un messaggio autentico.
    pub(crate) counter: Option<u64>,
}

/// Chiave dei messaggi a più destinatari.
pub(crate) struct GroupKey {
    pub(crate) index: usize,
    pub(crate) key: Zeroizing<[u8; 16]>,
    pub(crate) last_number: u64,
    /// Chiave dei messaggi di controllo, con il suo numero e l'ultimo messaggio già inviato.
    pub(crate) control: Option<([u8; 2], u64, Zeroizing<[u8; 16]>)>,
}

pub(crate) enum Step {
    /// Da ignorare: errato, ripetuto o di un estraneo.
    Ignored,
    Answer(Vec<u8>),
    /// Accordo raggiunto: dopo la risposta si usano le chiavi.
    Done {
        answer: Vec<u8>,
        traffic: Zeroizing<[u8; 16]>,
        group: GroupKey,
    },
    NewGroup {
        answer: Vec<u8>,
        group: GroupKey,
    },
    /// La rete non è quella annunciata: qualcuno ha cambiato gli annunci.
    Mismatch,
}

impl Handshake {
    /// `was_encrypted`: il messaggio è arrivato cifrato con le chiavi già in uso.
    pub(crate) fn receive(&mut self, bytes: &[u8], was_encrypted: bool) -> Step {
        let Some(message) = KeyMessage::parse(bytes, self.agreement) else {
            return Step::Ignored;
        };
        if message.flags & NEEDS_ANSWER == 0 {
            return Step::Ignored;
        }
        match (
            message.flags & PAIRWISE != 0,
            message.flags & SIGNED != 0,
            &self.keys,
        ) {
            (true, false, None) => self.first(&message),
            (true, true, _) => self.third(&message),
            // La chiave di gruppo si cambia solo dentro il collegamento cifrato.
            (false, true, Some(_)) if was_encrypted => self.new_group(&message),
            // Dopo l'accordo un nuovo inizio non si accetta: la rete può chiudere e ricominciare.
            _ => Step::Ignored,
        }
    }

    /// Il primo messaggio non è firmato: chiunque può averlo scritto, quindi non cambia nulla qui.
    fn first(&self, message: &KeyMessage<'_>) -> Step {
        let keys = self.derive(message.nonce);
        Step::Answer(build(
            self.agreement,
            &keys,
            PAIRWISE,
            message.counter,
            &self.nonce,
            &self.request,
        ))
    }

    fn third(&mut self, message: &KeyMessage<'_>) -> Step {
        const NEEDED: u16 = INSTALL | SECURE | ENCRYPTED;
        let keys = self.derive(message.nonce);
        if message.flags & NEEDED != NEEDED
            || !self.is_new(message)
            || !message.is_authentic(self.agreement, &keys)
        {
            return Step::Ignored;
        }
        // Senza la quarta risposta la rete ripete la richiesta. Le chiavi in uso non si toccano:
        // rimetterle farebbe ripartire i numeri dei messaggi.
        if let Some(current) = &self.keys {
            if *current.traffic != *keys.traffic {
                return Step::Ignored;
            }
            self.counter = Some(message.counter);
            return Step::Answer(self.confirm(&keys, PAIRWISE, message.counter));
        }
        let Some(data) = unwrap(&keys, message.data) else {
            return Step::Ignored;
        };
        // Senza le altre caratteristiche si userebbe il modo più vecchio di WPA3.
        let is_extension_same = self.agreement != Agreement::Sae
            || Elements(&data).find(RSN_EXTENSION) == self.extension.as_deref();
        if Elements(&data).find(RSN) != Some(&self.announced[..]) || !is_extension_same {
            return Step::Mismatch;
        }
        let Some(group) = group_key(&data, message.last_number, self.protects) else {
            return Step::Ignored;
        };
        self.counter = Some(message.counter);
        let answer = self.confirm(&keys, PAIRWISE, message.counter);
        let traffic = keys.traffic.clone();
        self.keys = Some(keys);
        Step::Done {
            answer,
            traffic,
            group,
        }
    }

    fn new_group(&mut self, message: &KeyMessage<'_>) -> Step {
        const NEEDED: u16 = SECURE | ENCRYPTED;
        let Some(keys) = &self.keys else {
            return Step::Ignored;
        };
        if message.flags & NEEDED != NEEDED
            || !self.is_new(message)
            || !message.is_authentic(self.agreement, keys)
        {
            return Step::Ignored;
        }
        let Some(group) = unwrap(keys, message.data)
            .and_then(|data| group_key(&data, message.last_number, self.protects))
        else {
            return Step::Ignored;
        };
        let answer = self.confirm(keys, 0, message.counter);
        self.counter = Some(message.counter);
        Step::NewGroup { answer, group }
    }

    fn derive(&self, other: &[u8; 32]) -> SessionKeys {
        SessionKeys::derive(
            self.agreement,
            &self.master,
            [self.own, self.access_point],
            [&self.nonce, other],
        )
    }

    fn confirm(&self, keys: &SessionKeys, flags: u16, counter: u64) -> Vec<u8> {
        build(self.agreement, keys, flags | SECURE, counter, &[0; 32], &[])
    }

    fn is_new(&self, message: &KeyMessage<'_>) -> bool {
        self.counter.is_none_or(|last| message.counter > last)
    }
}

/// Decifra gli elementi con le chiavi. Un errore indica dati alterati.
fn unwrap(keys: &SessionKeys, data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let length = data.len().checked_sub(8)?;
    let mut output = Zeroizing::new(vec![0; length]);
    KwAes128::new((&*keys.encryption).into())
        .unwrap_key(data, &mut output)
        .ok()?;
    Some(output)
}

fn group_key(data: &[u8], last_number: u64, protects: bool) -> Option<GroupKey> {
    let find = |kind: &[u8; 4]| {
        Elements(data).find_map(|(id, body)| (id == VENDOR).then(|| body.strip_prefix(kind))?)
    };
    let ([index, _], key) = find(&GROUP_KEY)?.split_first_chunk()?;
    let control = if protects {
        let ([id0, id1, n0, n1, n2, n3, n4, n5], key) = find(&CONTROL_KEY)?.split_first_chunk()?;
        let last = u64::from_le_bytes([*n0, *n1, *n2, *n3, *n4, *n5, 0, 0]);
        Some(([*id0, *id1], last, copy(key)?))
    } else {
        None
    };
    Some(GroupKey {
        index: usize::from(index & 3),
        key: copy(key)?,
        last_number,
        control,
    })
}

fn copy(key: &[u8]) -> Option<Zeroizing<[u8; 16]>> {
    let mut copy = Zeroizing::new([0; 16]);
    (key.len() == copy.len()).then(|| copy.copy_from_slice(key))?;
    Some(copy)
}
