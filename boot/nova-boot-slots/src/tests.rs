use super::*;

/// Partizione simulata, che si può interrompere durante una scrittura.
#[derive(Clone)]
struct Disk([Sector; 2]);

impl Disk {
    fn new(mut state: State) -> Self {
        let mut disk = Self([[0; SECTOR]; 2]);
        disk.save(&mut state);
        disk.save(&mut state);
        disk
    }

    fn load(&self) -> State {
        self.try_load().unwrap()
    }

    fn try_load(&self) -> Result<State, Error<()>> {
        State::read(|position, sector| {
            let index = COPIES.iter().position(|copy| *copy == position);
            *sector = self.0[index.unwrap()];
            Ok(())
        })
    }

    fn save(&mut self, state: &mut State) {
        let (position, sector) = state.next_copy();
        let index = COPIES.iter().position(|copy| *copy == position);
        self.0[index.unwrap()] = sector;
    }

    fn start(&mut self) -> Slot {
        let before = self.load();
        let mut state = before;
        let slot = state.choose();
        if state != before {
            self.save(&mut state);
        }
        slot
    }
}

fn state() -> State {
    let id = Guid::new;
    State::new([(id(1), id(2)), (id(3), id(4))], [1, 0, 0], id(5))
}

/// Disco con la versione 1.1.0 pronta nel secondo posto.
fn updated() -> Disk {
    let mut disk = Disk::new(state());
    let mut state = disk.load();
    assert_eq!(state.begin_update(), Ok(Slot::B));
    disk.save(&mut state);
    assert_eq!(disk.start(), Slot::A);
    let mut state = disk.load();
    state.finish_update([1, 1, 0]).unwrap();
    disk.save(&mut state);
    disk
}

#[test]
fn a_working_version_replaces_the_previous_one() {
    let mut disk = updated();
    assert_eq!(disk.start(), Slot::B);
    let mut state = disk.load();
    assert_eq!(state.find(Guid::new(3)), Some(Slot::B));
    assert_eq!(state.find(Guid::new(2)), None);
    // Durante la prova quella precedente non si tocca.
    assert_eq!(state.begin_update(), Err(NotAllowed));
    state.confirm(Slot::B).unwrap();
    assert_eq!(state.confirm(Slot::B), Err(NotAllowed));
    disk.save(&mut state);
    for _ in 0..5 {
        assert_eq!(disk.start(), Slot::B);
    }
    assert_eq!(disk.load().system(Slot::B).version, [1, 1, 0]);
    // La successiva prende il posto della prima.
    assert_eq!(disk.load().begin_update(), Ok(Slot::A));
}

#[test]
fn a_broken_version_is_abandoned() {
    let mut disk = updated();
    // Prima di riavviare si può sostituire ciò che è pronto.
    assert_eq!(disk.load().begin_update(), Ok(Slot::B));
    let started: [_; 5] = core::array::from_fn(|_| disk.start());
    assert_eq!(started, [Slot::B, Slot::B, Slot::A, Slot::A, Slot::A]);
    let mut state = disk.load();
    assert_eq!(state.system(Slot::B).status, Status::Failed);
    assert_eq!(state.confirm(Slot::B), Err(NotAllowed));
    assert_eq!(state.finish_update([1, 2, 0]), Err(NotAllowed));
    assert_eq!(state.begin_update(), Ok(Slot::B));

    let mut disk = updated();
    assert_eq!(disk.start(), Slot::B);
    let mut state = disk.load();
    state.reject(Slot::B).unwrap();
    disk.save(&mut state);
    assert_eq!(disk.start(), Slot::A);
    assert_eq!(disk.load().reject(Slot::A), Err(NotAllowed));
}

#[test]
fn a_failure_keeps_its_number_until_the_next_one() {
    let mut disk = updated();
    let mut last = None;
    for _ in 0..2 {
        assert_eq!(disk.load().failure(), None);
        while disk.start() == Slot::B {
            assert_eq!(disk.load().failure(), None);
        }
        let failure = disk.load().failure();
        assert!(failure.is_some() && failure != last);
        for _ in 0..3 {
            assert_eq!(disk.start(), Slot::A);
            assert_eq!(disk.load().failure(), failure);
        }
        last = failure;

        let mut state = disk.load();
        state.begin_update().unwrap();
        state.finish_update([1, 2, 0]).unwrap();
        disk.save(&mut state);
    }
}

#[test]
fn an_interrupted_write_keeps_the_previous_state() {
    let disk = updated();
    let previous = disk.load();
    let mut next = previous;
    let slot = next.choose();
    let (position, sector) = next.next_copy();
    let index = COPIES.iter().position(|copy| *copy == position).unwrap();
    for written in 0..SECTOR {
        let mut disk = disk.clone();
        disk.0[index][..written].copy_from_slice(&sector[..written]);
        let found = disk.load();
        assert!(found == previous || found == next, "{written}");
        assert_eq!(disk.start(), slot);
    }
}

#[test]
fn damaged_states_are_refused() {
    let disk = Disk::new(state());
    for copy in 0..2 {
        for at in 0..SECTOR {
            let mut disk = disk.clone();
            disk.0[copy][at] ^= 1;
            assert_eq!(disk.load().systems, state().systems, "{at}");
            disk.0[1 - copy] = disk.0[copy];
            assert_eq!(disk.try_load(), Err(Error::Damaged), "{at}");
        }
    }
    // Una versione non confermata non può essere quella attiva.
    let mut wrong = state();
    wrong.systems[0].status = Status::Failed;
    assert_eq!(State::decode(&wrong.encode()), None);
    let read = |_, _: &mut Sector| Err(7);
    assert_eq!(State::read(read), Err(Error::Disk(7)));
}

#[test]
fn another_environment_can_go_back() {
    let mut state = updated().load();
    // La seconda versione non è mai partita.
    assert_eq!(state.switch(), Err(NotAllowed));
    assert_eq!(state.choose(), Slot::B);
    assert_eq!(state.begin_update(), Err(NotAllowed));
    state.confirm(Slot::B).unwrap();
    assert_eq!(state.switch(), Ok(Slot::A));
    assert_eq!(state.choose(), Slot::A);
    assert_eq!(state.system(Slot::B).status, Status::Confirmed);

    // Una versione in prova si può sostituire solo da fuori.
    let mut state = updated().load();
    assert_eq!(state.choose(), Slot::B);
    state.stop();
    assert_eq!(state.begin_update(), Ok(Slot::B));
}
