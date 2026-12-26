//! Limiti alla riproduzione: niente ripetizioni ravvicinate, niente raffiche e pochi suoni insieme.
//!
//! Un suono che non può partire subito si perde: in ritardo non indicherebbe più l'evento giusto.
//! Così non c'è nessuna coda che possa crescere.

use alloc::vec::Vec;
use core::time::Duration;

use crate::catalog::Tier;

/// Suoni nello stesso momento.
pub const VOICES: usize = 2;
/// Lo stesso evento non si ripete prima di questo tempo, né mentre il suo suono è in corso.
pub const REPEAT: Duration = Duration::from_millis(500);
/// Suoni che possono iniziare in [`BURST_WINDOW`]. Quelli del profilo Minimal si sentono comunque.
pub const BURST: usize = 4;
pub const BURST_WINDOW: Duration = Duration::from_secs(2);

/// Tra due suoni chiesti dalle applicazioni, tutte insieme: non devono coprire quelli del sistema.
pub const APPLICATION_PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Il suono parte in questo posto, da 0 a [`VOICES`] escluso. Se era occupato, il suono precedente
    /// si ferma.
    Play(usize),
    /// Lo stesso evento è appena stato segnalato.
    Repeated,
    /// Troppi suoni in poco tempo.
    Burst,
    /// I posti sono occupati da suoni altrettanto importanti.
    Busy,
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    sound: usize,
    tier: Tier,
}

/// Suoni in corso e iniziati da poco. Un suono si indica con la posizione nel catalogo.
#[derive(Clone, Debug, Default)]
pub struct Voices {
    playing: [Option<Voice>; VOICES],
    /// Al massimo quelli iniziati in [`BURST_WINDOW`]. Ogni evento vi compare poche volte, perché le
    /// ripetizioni sono limitate.
    recent: Vec<(Duration, Voice)>,
    /// Ultimo suono iniziato per un'applicazione.
    application: Option<Duration>,
}

impl Voices {
    /// Decide se un suono può partire. `now` non torna mai indietro.
    pub fn request(&mut self, now: Duration, sound: usize, tier: Tier) -> Decision {
        let age = |start: Duration| now.saturating_sub(start);
        self.recent.retain(|(start, _)| age(*start) < BURST_WINDOW);
        let is_playing = self.playing.iter().flatten().any(|one| one.sound == sound);
        let mut recent = self.recent.iter();
        if is_playing || recent.any(|(start, one)| one.sound == sound && age(*start) < REPEAT) {
            return Decision::Repeated;
        }
        if tier != Tier::Minimal {
            let ordinary = self.recent.iter();
            let ordinary = ordinary.filter(|(_, one)| one.tier != Tier::Minimal);
            if ordinary.count() >= BURST {
                return Decision::Burst;
            }
        }
        let Some(slot) = self.slot(tier) else {
            return Decision::Busy;
        };
        let voice = Voice { sound, tier };
        self.playing[slot] = Some(voice);
        self.recent.push((now, voice));
        Decision::Play(slot)
    }

    /// Come [`Self::request`], per un'applicazione. Il suo suono è sempre il meno importante.
    pub fn request_application(&mut self, now: Duration, sound: usize) -> Decision {
        let is_early = |last| now.saturating_sub(last) < APPLICATION_PAUSE;
        if self.application.is_some_and(is_early) {
            return Decision::Burst;
        }
        let decision = self.request(now, sound, Tier::Complete);
        if let Decision::Play(_) = decision {
            self.application = Some(now);
        }
        decision
    }

    /// Posto per un'anteprima, che l'utente ha chiesto e quindi parte sempre. Se lo stesso suono è in
    /// corso ricomincia.
    pub fn preview(&mut self, sound: usize, tier: Tier) -> usize {
        let voices = self.playing.iter();
        let same = voices
            .clone()
            .position(|one| one.is_some_and(|one| one.sound == sound));
        let slot = same.or_else(|| self.slot(tier)).unwrap_or(0);
        self.playing[slot] = Some(Voice { sound, tier });
        slot
    }

    /// Un posto libero, altrimenti quello del suono meno importante, se lo è meno di `tier`.
    fn slot(&self, tier: Tier) -> Option<usize> {
        let free = self.playing.iter().position(Option::is_none);
        free.or_else(|| {
            let voices = self.playing.iter().enumerate();
            let voices = voices.filter_map(|(slot, voice)| voice.map(|one| (slot, one.tier)));
            let least = voices.max_by_key(|(_, tier)| *tier);
            least
                .filter(|(_, least)| *least > tier)
                .map(|(slot, _)| slot)
        })
    }

    /// Il suono in quel posto è finito, o non si è potuto suonare.
    pub fn finish(&mut self, slot: usize) {
        if let Some(voice) = self.playing.get_mut(slot) {
            *voice = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(milliseconds: u64) -> Duration {
        Duration::from_millis(milliseconds)
    }

    #[test]
    fn the_same_sound_is_not_repeated() {
        let mut voices = Voices::default();
        assert_eq!(voices.request(at(0), 7, Tier::Standard), Decision::Play(0));
        // Ancora in corso, anche dopo molto tempo.
        assert_eq!(
            voices.request(at(900), 7, Tier::Standard),
            Decision::Repeated
        );
        voices.finish(0);
        assert_eq!(
            voices.request(at(900), 7, Tier::Standard),
            Decision::Play(0)
        );
        voices.finish(0);
        assert_eq!(
            voices.request(at(1399), 7, Tier::Standard),
            Decision::Repeated
        );
        assert_eq!(
            voices.request(at(1400), 7, Tier::Standard),
            Decision::Play(0)
        );
    }

    #[test]
    fn important_sounds_take_the_place_of_others() {
        let mut voices = Voices::default();
        assert_eq!(voices.request(at(0), 0, Tier::Standard), Decision::Play(0));
        assert_eq!(voices.request(at(0), 1, Tier::Complete), Decision::Play(1));
        assert_eq!(voices.request(at(1), 2, Tier::Complete), Decision::Busy);
        assert_eq!(voices.request(at(2), 3, Tier::Standard), Decision::Play(1));
        assert_eq!(voices.request(at(3), 4, Tier::Standard), Decision::Busy);
        for sound in [5, 6] {
            let decision = voices.request(at(4), sound, Tier::Minimal);
            assert!(matches!(decision, Decision::Play(_)));
        }
        assert_eq!(voices.request(at(5), 7, Tier::Minimal), Decision::Busy);
    }

    #[test]
    fn a_burst_is_cut_but_not_for_important_sounds() {
        let mut voices = Voices::default();
        for sound in 0..BURST {
            let decision = voices.request(at(sound as u64), sound, Tier::Complete);
            assert_eq!(decision, Decision::Play(0));
            voices.finish(0);
        }
        assert_eq!(voices.request(at(10), 9, Tier::Standard), Decision::Burst);
        assert_eq!(voices.request(at(10), 8, Tier::Minimal), Decision::Play(0));
        voices.finish(0);
        // Il primo suono esce dal conteggio, quello importante non vi è mai entrato.
        assert_eq!(voices.request(at(1999), 9, Tier::Standard), Decision::Burst);
        assert_eq!(
            voices.request(at(2000), 9, Tier::Standard),
            Decision::Play(0)
        );
    }

    #[test]
    fn applications_cannot_crowd_out_the_system() {
        let mut voices = Voices::default();
        assert_eq!(voices.request_application(at(0), 0), Decision::Play(0));
        voices.finish(0);
        assert_eq!(voices.request_application(at(1999), 1), Decision::Burst);
        // Al sistema restano gli altri posti della raffica.
        for sound in 2..=BURST {
            let decision = voices.request(at(1999), sound, Tier::Standard);
            assert_eq!(decision, Decision::Play(0));
            voices.finish(0);
        }
        // Un rifiuto non prolunga l'attesa.
        assert_eq!(
            voices.request(at(4000), 8, Tier::Standard),
            Decision::Play(0)
        );
        assert_eq!(
            voices.request(at(4000), 9, Tier::Standard),
            Decision::Play(1)
        );
        assert_eq!(voices.request_application(at(4000), 1), Decision::Busy);
        voices.finish(1);
        assert_eq!(voices.request_application(at(4000), 1), Decision::Play(1));
        assert_eq!(
            voices.request(at(4001), 10, Tier::Standard),
            Decision::Play(1)
        );
    }

    #[test]
    fn a_preview_always_starts() {
        let mut voices = Voices::default();
        assert_eq!(voices.preview(3, Tier::Complete), 0);
        assert_eq!(voices.preview(3, Tier::Complete), 0);
        assert_eq!(voices.preview(4, Tier::Minimal), 1);
        assert_eq!(voices.preview(5, Tier::Minimal), 0);
        // Tutti i posti sono di suoni importanti.
        assert_eq!(voices.preview(6, Tier::Complete), 0);
        // Un'anteprima non consuma la raffica del sistema.
        assert!(voices.recent.is_empty());
    }

    #[test]
    fn memory_stays_limited() {
        let mut voices = Voices::default();
        let mut started = 0;
        for time in 0..60_000 {
            let (sound, tier) = match time % 10 {
                sound @ 0..6 => (sound, Tier::Minimal),
                sound => (sound, Tier::Standard),
            };
            if let Decision::Play(slot) = voices.request(at(time), sound as usize, tier) {
                started += 1;
                voices.finish(slot);
            }
            assert!(voices.recent.len() <= BURST + 6 * 4);
        }
        assert!(started > 0);
        voices.finish(VOICES);
    }
}
