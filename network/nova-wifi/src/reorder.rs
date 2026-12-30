//! Messaggi ricevuti a gruppi. Di un gruppo la rete ripete solo quelli che mancano, che quindi arrivano dopo i
//! successivi: qui tornano nell'ordine in cui sono stati inviati. Vedere 802.11, capitolo 10.25.6.
//!
//! I numeri che danno l'ordine non sono autenticati. Perciò qui arrivano solo messaggi già decifrati, e all'uscita chi li
//! usa controlla di nuovo il numero della cifratura, che invece lo è: un ordine falso può far perdere messaggi, mai
//! farne accettare due volte uno vecchio.

use core::time::Duration;
use std::collections::VecDeque;

use crate::frame::Address;

/// Messaggi di un gruppo, al massimo. È anche il limite di quelli in attesa.
pub(crate) const LARGEST_WINDOW: u16 = 64;
/// Attesa di un messaggio mancante. Oltre, la rete ha rinunciato a ripeterlo.
const PATIENCE: Duration = Duration::from_millis(100);
/// I numeri hanno 12 bit. Quelli nella metà precedente sono già passati.
const NUMBERS: u16 = 0x1000;

/// Un messaggio di dati, decifrato.
pub(crate) struct Arrived {
    /// Numero della cifratura, ancora da confrontare con l'ultimo accettato. `None` se il confronto è già stato fatto, o
    /// se la rete è aperta.
    pub(crate) number: Option<u64>,
    pub(crate) priority: usize,
    pub(crate) receiver: Address,
    pub(crate) source: Address,
    pub(crate) was_encrypted: bool,
    pub(crate) body: Vec<u8>,
}

/// Gruppi concordati con la rete per una priorità.
pub(crate) struct Reorder {
    /// Numero dell'accordo, scelto dalla rete.
    pub(crate) token: u8,
    /// Prossimo messaggio atteso.
    next: u16,
    size: usize,
    /// Dal prossimo in poi. Il primo manca sempre.
    waiting: VecDeque<Option<(Duration, Arrived)>>,
}

impl Reorder {
    /// `size` è al massimo [`LARGEST_WINDOW`].
    pub(crate) fn new(token: u8, next: u16, size: u16) -> Self {
        Self {
            token,
            next: next % NUMBERS,
            size: size.clamp(1, LARGEST_WINDOW).into(),
            waiting: VecDeque::new(),
        }
    }

    /// Aggiunge un messaggio, e mette in `ready` quelli che si possono usare.
    pub(crate) fn insert(
        &mut self,
        number: u16,
        arrived: Arrived,
        now: Duration,
        ready: &mut Vec<Arrived>,
    ) {
        let mut ahead = usize::from(number.wrapping_sub(self.next) % NUMBERS);
        if ahead >= usize::from(NUMBERS / 2) {
            // Già passato, o l'accordo indicava un inizio falso. Con la cifratura lo decide il suo numero.
            if arrived.number.is_some() {
                ready.push(arrived);
            }
            return;
        }
        if ahead >= self.size {
            // La rete è andata avanti: ha rinunciato ai primi.
            self.skip(ahead + 1 - self.size, ready);
            ahead = self.size - 1;
        }
        if self.waiting.len() <= ahead {
            self.waiting.resize_with(ahead + 1, || None);
        }
        // Di due con lo stesso numero vale il primo.
        self.waiting[ahead].get_or_insert((now, arrived));
        self.release(ready);
    }

    /// Smette di attendere i messaggi che mancano da troppo.
    pub(crate) fn expire(&mut self, now: Duration, ready: &mut Vec<Arrived>) {
        while let Some((missing, since)) = self.first()
            && now >= since + PATIENCE
        {
            self.skip(missing, ready);
            self.release(ready);
        }
    }

    /// Consegna tutti quelli in attesa: l'accordo è finito.
    pub(crate) fn finish(&mut self, ready: &mut Vec<Arrived>) {
        self.skip(self.waiting.len(), ready);
    }

    /// Quanti ne mancano prima del primo in attesa, e da quando quello è arrivato.
    fn first(&self) -> Option<(usize, Duration)> {
        let mut places = self.waiting.iter().enumerate();
        places.find_map(|(index, place)| place.as_ref().map(|(since, _)| (index, *since)))
    }

    /// Avanza di `count` numeri.
    fn skip(&mut self, count: usize, ready: &mut Vec<Arrived>) {
        let places = self.waiting.drain(..count.min(self.waiting.len()));
        ready.extend(places.flatten().map(|(_, arrived)| arrived));
        // `count` è minore di 4096.
        self.next = (self.next + count as u16) % NUMBERS;
    }

    fn release(&mut self, ready: &mut Vec<Arrived>) {
        let count = self.waiting.iter().take_while(|it| it.is_some()).count();
        self.skip(count, ready);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arrived(number: u16) -> Arrived {
        Arrived {
            number: Some(number.into()),
            priority: 0,
            receiver: Address([2; 6]),
            source: Address([4; 6]),
            was_encrypted: true,
            body: Vec::new(),
        }
    }

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    /// Numeri consegnati dopo ogni arrivo.
    fn insert(reorder: &mut Reorder, number: u16, now: u64) -> Vec<u64> {
        let mut ready = Vec::new();
        reorder.insert(number, arrived(number), at(now), &mut ready);
        numbers(&ready)
    }

    fn numbers(ready: &[Arrived]) -> Vec<u64> {
        ready.iter().filter_map(|it| it.number).collect()
    }

    #[test]
    fn messages_return_to_their_order() {
        let mut reorder = Reorder::new(1, 4094, 64);
        assert_eq!(insert(&mut reorder, 4094, 0), [4094]);
        assert!(insert(&mut reorder, 0, 0).is_empty());
        assert!(insert(&mut reorder, 2, 0).is_empty());
        // Lo stesso numero due volte.
        assert!(insert(&mut reorder, 2, 0).is_empty());
        assert_eq!(insert(&mut reorder, 4095, 0), [4095, 0]);
        assert_eq!(insert(&mut reorder, 1, 0), [1, 2]);
    }

    #[test]
    fn missing_messages_are_not_awaited_forever() {
        let mut reorder = Reorder::new(1, 0, 64);
        for number in [1, 2, 5] {
            assert!(insert(&mut reorder, number, 10).is_empty());
        }
        let mut ready = Vec::new();
        reorder.expire(at(109), &mut ready);
        assert!(ready.is_empty());
        reorder.expire(at(110), &mut ready);
        assert_eq!(numbers(&ready), [1, 2, 5]);
        assert_eq!(insert(&mut reorder, 6, 120), [6]);

        assert!(insert(&mut reorder, 9, 130).is_empty());
        let mut ready = Vec::new();
        reorder.finish(&mut ready);
        assert_eq!(numbers(&ready), [9]);
        assert_eq!(insert(&mut reorder, 10, 130), [10]);
    }

    #[test]
    fn the_window_never_grows() {
        let mut reorder = Reorder::new(1, 0, 1000);
        for number in 1..64 {
            assert!(insert(&mut reorder, number, 0).is_empty());
        }
        // Il numero 0 non è più atteso.
        let expected: Vec<u64> = (1..=64).collect();
        assert_eq!(insert(&mut reorder, 64, 0), expected);
        // Un salto lungo.
        assert!(insert(&mut reorder, 66, 0).is_empty());
        assert_eq!(insert(&mut reorder, 2000, 0), [66]);
        assert_eq!(reorder.waiting.len(), 64);
        // Uno già passato: decide il numero della cifratura, se c'è.
        assert_eq!(insert(&mut reorder, 60, 0), [60]);
        let mut ready = Vec::new();
        let open = Arrived {
            number: None,
            ..arrived(60)
        };
        reorder.insert(60, open, at(0), &mut ready);
        assert!(ready.is_empty());
    }
}
