extern crate std;
use std::vec::Vec;

use super::*;

type Small = Scheduler<16, 4>;

fn scheduler(processors: usize) -> Small {
    let mut scheduler = Small::new();
    for processor in 0..processors {
        scheduler.set_online(processor);
    }
    scheduler
}

fn add(scheduler: &mut Small, class: Class) -> ThreadId {
    scheduler.add(class, Affinity::ANY).unwrap()
}

/// Esegue turni completi su ogni processore, senza attese, per `turns` volte.
fn run(scheduler: &mut Small, processors: usize, turns: u64) {
    for turn in 1..=turns {
        for processor in 0..processors {
            scheduler.switch(processor, Leave::TurnEnded, turn * SLICE, SLICE);
        }
    }
}

fn used(scheduler: &Small, id: ThreadId) -> u64 {
    scheduler.used(id).unwrap() / SLICE
}

#[test]
fn equal_threads_share_time_equally() {
    let mut scheduler = scheduler(2);
    let threads: Vec<_> = (0..5)
        .map(|_| add(&mut scheduler, Class::Interactive))
        .collect();
    run(&mut scheduler, 2, 1000);
    for thread in threads {
        assert!((399..=401).contains(&used(&scheduler, thread)));
    }
}

#[test]
fn weights_divide_time_and_exclude_nobody() {
    let mut scheduler = scheduler(1);
    let interactive = add(&mut scheduler, Class::Interactive);
    let background = add(&mut scheduler, Class::Background);
    let idle = add(&mut scheduler, Class::Idle);
    run(&mut scheduler, 1, 7300);
    // Pesi 64, 8 e 1.
    assert!((6390..=6410).contains(&used(&scheduler, interactive)));
    assert!((795..=805).contains(&used(&scheduler, background)));
    assert!((99..=101).contains(&used(&scheduler, idle)));
}

#[test]
fn priority_classes_go_first_but_leave_room() {
    let mut scheduler = scheduler(1);
    let background = add(&mut scheduler, Class::Background);
    let realtime = add(&mut scheduler, Class::Realtime);
    let critical = add(&mut scheduler, Class::Critical);
    assert_eq!(scheduler.switch(0, Leave::TurnEnded, 0, 0), Some(critical));
    scheduler.switch(0, Leave::Waiting, 0, 0);
    assert_eq!(scheduler.running(0), Some(realtime));
    run(&mut scheduler, 1, 2500);
    let share = used(&scheduler, background);
    assert!((480..=520).contains(&share), "{share}");

    // Senza altri in attesa il limite non si applica.
    let mut scheduler = Small::new();
    scheduler.set_online(0);
    let realtime = add(&mut scheduler, Class::Realtime);
    run(&mut scheduler, 1, 1000);
    assert_eq!(used(&scheduler, realtime), 999);
}

#[test]
fn equal_priority_threads_take_turns() {
    let mut scheduler = scheduler(1);
    let threads = [(); 3].map(|()| add(&mut scheduler, Class::Realtime));
    let mut order = Vec::new();
    for turn in 0..6 {
        order.push(scheduler.switch(0, Leave::TurnEnded, turn, 0).unwrap());
    }
    assert_eq!(order, [threads, threads].concat());
    // Chi viene interrotto a metà turno non perde il posto.
    let current = scheduler.running(0);
    assert_eq!(current, Some(threads[2]));
    scheduler.switch(0, Leave::TurnEnded, 0, 0);
    assert_eq!(
        scheduler.switch(0, Leave::Preempted, 0, 0),
        Some(threads[0])
    );
}

#[test]
fn early_wake_is_not_lost() {
    let mut scheduler = scheduler(1);
    let thread = add(&mut scheduler, Class::Interactive);
    scheduler.switch(0, Leave::TurnEnded, 0, 0);
    scheduler.wake(thread);
    assert_eq!(scheduler.switch(0, Leave::Waiting, 0, 0), Some(thread));
    assert_eq!(scheduler.switch(0, Leave::Waiting, 0, 0), None);
    assert_eq!(scheduler.state(thread), Some(State::Waiting));
    scheduler.wake(thread);
    assert_eq!(scheduler.processor_to_notify(), Some(0));
    assert_eq!(scheduler.switch(0, Leave::Waiting, 0, 0), Some(thread));
}

#[test]
fn sleeping_does_not_accumulate_credit() {
    let mut scheduler = scheduler(1);
    let sleeper = add(&mut scheduler, Class::Interactive);
    let worker = add(&mut scheduler, Class::Interactive);
    assert_eq!(scheduler.switch(0, Leave::TurnEnded, 0, 0), Some(sleeper));
    assert_eq!(scheduler.switch(0, Leave::Waiting, 0, 0), Some(worker));
    run(&mut scheduler, 1, 1000);
    scheduler.wake(sleeper);
    // Risponde subito, ma poi il tempo si divide a metà.
    assert_eq!(scheduler.processor_to_notify(), Some(0));
    let before = used(&scheduler, worker);
    run(&mut scheduler, 1, 100);
    let share = used(&scheduler, worker) - before;
    assert!((48..=51).contains(&share), "{share}");
}

#[test]
fn affinity_is_respected() {
    let mut scheduler = scheduler(2);
    let pinned = scheduler.add(Class::Critical, Affinity::only(1)).unwrap();
    assert_eq!(scheduler.switch(0, Leave::TurnEnded, 0, 0), None);
    assert_eq!(scheduler.processor_to_notify(), Some(1));
    assert_eq!(scheduler.switch(1, Leave::TurnEnded, 0, 0), Some(pinned));
    assert_eq!(scheduler.processor_to_notify(), None);
}

#[test]
fn urgent_threads_choose_the_least_urgent_processor() {
    let mut scheduler = scheduler(3);
    for class in [Class::Realtime, Class::Interactive, Class::Interactive] {
        add(&mut scheduler, class);
    }
    for processor in 0..3 {
        scheduler.switch(processor, Leave::TurnEnded, 0, 0);
    }
    assert_eq!(scheduler.processor_to_notify(), None);
    add(&mut scheduler, Class::Interactive);
    assert_eq!(scheduler.processor_to_notify(), None, "nessun vantaggio");
    add(&mut scheduler, Class::Critical);
    assert_eq!(scheduler.processor_to_notify(), Some(1));
}

#[test]
fn ended_threads_free_their_place_once() {
    let mut scheduler = scheduler(1);
    let first = add(&mut scheduler, Class::Interactive);
    assert!(!scheduler.remove(first), "ancora pronto");
    scheduler.switch(0, Leave::TurnEnded, 0, 0);
    scheduler.switch(0, Leave::Ended, 0, 0);
    assert_eq!(scheduler.ended(), Some(first));
    assert!(scheduler.remove(first));
    assert!(!scheduler.remove(first));

    let second = add(&mut scheduler, Class::Interactive);
    assert_eq!(second.slot(), first.slot());
    assert_ne!(second, first);
    scheduler.wake(first);
    assert_eq!(scheduler.state(first), None);
    for _ in 1..16 {
        add(&mut scheduler, Class::Idle);
    }
    assert_eq!(scheduler.add(Class::Idle, Affinity::ANY), Err(Full));
}
