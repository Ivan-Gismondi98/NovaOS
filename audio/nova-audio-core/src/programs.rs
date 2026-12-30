//! Albero dei programmi che usano l'audio, con volumi e permessi.

use alloc::vec::Vec;

use nova_audio_protocol::{Access, Position, Role, Volume};

use crate::Gain;

struct Program {
    /// Mai zero e mai riutilizzato.
    number: u32,
    /// Chi lo ha creato, se c'è ancora.
    parent: Option<u32>,
    access: Access,
    volume: Volume,
    position: Position,
    role: Role,
    /// Volume ereditato da chi lo aveva creato e non c'è più.
    inherited: Gain,
}

/// Programmi collegati. I permessi e il volume di ognuno comprendono quelli di chi lo ha creato.
#[derive(Default)]
pub struct Programs {
    all: Vec<Program>,
    last: u32,
}

impl Programs {
    /// Aggiunge un programma e ne restituisce il numero.
    ///
    /// # Panics
    ///
    /// Dopo quattro miliardi di programmi.
    pub fn add(&mut self, parent: Option<u32>, access: Access) -> u32 {
        let Some(number) = self.last.checked_add(1) else {
            panic!("numeri dei programmi esauriti");
        };
        self.last = number;
        self.all.push(Program {
            number,
            parent,
            access,
            volume: Volume::FULL,
            position: Position::CENTER,
            role: Role::Ordinary,
            inherited: Gain::FULL,
        });
        number
    }

    /// Toglie un programma. Quelli che aveva creato restano, con i suoi limiti, e passano a chi aveva creato
    /// lui.
    pub fn remove(&mut self, number: u32) {
        let Some(index) = self.all.iter().position(|one| one.number == number) else {
            return;
        };
        let removed = self.all.swap_remove(index);
        let gain = removed.inherited.and(removed.volume.into());
        for child in &mut self.all {
            if child.parent == Some(number) {
                child.parent = removed.parent;
                child.access = child.access.and(removed.access);
                child.inherited = child.inherited.and(gain);
                child.position = child.position.and(removed.position);
                if child.role == Role::Ordinary {
                    child.role = removed.role;
                }
            }
        }
    }

    fn find(&self, number: u32) -> Option<&Program> {
        self.all.iter().find(|one| one.number == number)
    }

    /// Il programma, chi lo ha creato, e così via.
    fn line(&self, number: u32) -> impl Iterator<Item = &Program> {
        let first = self.find(number);
        core::iter::successors(first, |one| one.parent.and_then(|parent| self.find(parent)))
    }

    /// Vero se `number` è `ancestor`, oppure è stato creato da lui o da un programma creato da lui.
    #[must_use]
    pub fn belongs_to(&self, number: u32, ancestor: u32) -> bool {
        self.line(number).any(|one| one.number == ancestor)
    }

    /// Vero se `owner` può controllare `number`: lo ha creato, anche tramite altri, e non è lui stesso.
    #[must_use]
    pub fn controls(&self, owner: u32, number: u32) -> bool {
        owner != number && self.belongs_to(number, owner)
    }

    /// Permessi effettivi. Un programma sconosciuto non ne ha.
    #[must_use]
    pub fn access(&self, number: u32) -> Access {
        let all = self.line(number).map(|one| one.access);
        all.reduce(Access::and).unwrap_or_default()
    }

    /// Volume effettivo.
    #[must_use]
    pub fn gain(&self, number: u32) -> Gain {
        self.line(number).fold(Gain::FULL, |gain, one| {
            gain.and(one.inherited).and(one.volume.into())
        })
    }

    /// Posizione effettiva: si sommano gli spostamenti di chi lo ha creato.
    #[must_use]
    pub fn position(&self, number: u32) -> Position {
        let all = self.line(number).map(|one| one.position);
        all.reduce(Position::and).unwrap_or_default()
    }

    pub fn set_position(&mut self, number: u32, position: Position) {
        if let Some(one) = self.all.iter_mut().find(|one| one.number == number) {
            one.position = position;
        }
    }

    /// Ruolo effettivo: quello del programma o, se non ne ha uno, di chi lo ha creato.
    #[must_use]
    pub fn role(&self, number: u32) -> Role {
        let mut all = self.line(number).map(|one| one.role);
        all.find(|role| *role != Role::Ordinary).unwrap_or_default()
    }

    pub fn set_role(&mut self, number: u32, role: Role) {
        if let Some(one) = self.all.iter_mut().find(|one| one.number == number) {
            one.role = role;
        }
    }

    /// Volume scelto per questo programma, senza quelli di chi lo ha creato.
    #[must_use]
    pub fn volume(&self, number: u32) -> Option<Volume> {
        self.find(number).map(|one| one.volume)
    }

    pub fn set_volume(&mut self, number: u32, volume: Volume) {
        if let Some(one) = self.all.iter_mut().find(|one| one.number == number) {
            one.volume = volume;
        }
    }

    pub fn set_access(&mut self, number: u32, access: Access) {
        if let Some(one) = self.all.iter_mut().find(|one| one.number == number) {
            one.access = access;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAY: Access = Access {
        can_play: true,
        can_record: false,
        can_control: false,
    };

    fn volume(level: u8) -> Volume {
        Volume::new(level, false).unwrap()
    }

    #[test]
    fn limits_reach_every_descendant() {
        let mut programs = Programs::default();
        let session = programs.add(None, Access::ALL);
        let app = programs.add(Some(session), Access::ALL);
        let helper = programs.add(Some(app), Access::ALL);
        assert_eq!(programs.access(helper), Access::ALL);
        assert_eq!(programs.gain(helper), Gain::FULL);

        programs.set_access(app, PLAY);
        programs.set_volume(app, volume(50));
        programs.set_volume(session, volume(50));
        assert_eq!(programs.access(helper), PLAY);
        assert_eq!(programs.access(session), Access::ALL);
        let half: Gain = volume(50).into();
        assert_eq!(programs.gain(helper), half.and(half));
        assert_eq!(programs.gain(session), half);
        assert_eq!(programs.volume(helper), Some(Volume::FULL));

        programs.set_volume(session, Volume::new(50, true).unwrap());
        assert_eq!(programs.gain(helper), Volume::new(0, false).unwrap().into());
    }

    #[test]
    fn leaving_does_not_free_the_descendants() {
        let mut programs = Programs::default();
        let session = programs.add(None, Access::ALL);
        let app = programs.add(Some(session), PLAY);
        let helper = programs.add(Some(app), Access::ALL);
        programs.set_volume(app, volume(50));
        let place = |value| Position::new(value).unwrap();
        programs.set_position(app, place(70));
        programs.set_position(helper, place(50));
        assert_eq!(programs.position(helper), place(100));
        programs.set_position(helper, place(-20));
        let before = programs.gain(helper);
        programs.remove(app);
        assert_eq!(programs.position(helper), place(50));
        assert_eq!(programs.access(helper), PLAY);
        assert_eq!(programs.gain(helper), before);
        // Ora lo controlla chi aveva creato l'applicazione.
        assert!(programs.controls(session, helper));
        programs.set_access(session, Access::default());
        assert_eq!(programs.access(helper), Access::default());

        programs.remove(session);
        assert_eq!(programs.access(helper), Access::default());
        assert_eq!(programs.gain(helper), before);
        programs.remove(helper);
        programs.remove(helper);
        assert_eq!(programs.access(helper), Access::default());
        // I numeri non si ripetono.
        assert!(programs.add(None, PLAY) > helper);
    }

    #[test]
    fn roles_reach_the_descendants() {
        let mut programs = Programs::default();
        let sounds = programs.add(None, Access::ALL);
        let output = programs.add(Some(sounds), PLAY);
        let voice = programs.add(None, Access::ALL);
        programs.set_role(voice, Role::Voice);
        assert_eq!(programs.role(output), Role::Ordinary);
        programs.set_role(sounds, Role::Yielding);
        assert_eq!(programs.role(output), Role::Yielding);
        assert_eq!(programs.role(voice), Role::Voice);
        programs.remove(sounds);
        assert_eq!(programs.role(output), Role::Yielding);
        assert_eq!(programs.role(sounds), Role::Ordinary);
    }

    #[test]
    fn control_goes_only_downwards() {
        let mut programs = Programs::default();
        let session = programs.add(None, Access::ALL);
        let [first, second] = [(); 2].map(|()| programs.add(Some(session), PLAY));
        let other = programs.add(None, Access::ALL);
        assert!(programs.controls(session, first));
        for (owner, number) in [
            (first, session),
            (first, second),
            (first, first),
            (other, first),
            (session, other),
            (session, 0),
            (0, session),
            (session, 99),
        ] {
            assert!(!programs.controls(owner, number), "{owner} {number}");
        }
        assert!(programs.belongs_to(first, first));
    }
}
