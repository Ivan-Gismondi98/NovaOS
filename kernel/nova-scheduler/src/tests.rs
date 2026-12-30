extern crate std;
use core::ops::Range;

use std::vec::Vec;

use super::*;

type Small = Scheduler<16, 4>;

fn own_core(processor: usize) -> Place {
    Place {
        core: processor as u32,
        ..Place::default()
    }
}

fn scheduler(processors: usize) -> Small {
    let mut scheduler = Small::new();
    for processor in 0..processors {
        scheduler.set_online(processor, own_core(processor));
    }
    scheduler
}

fn add(scheduler: &mut Small, class: Class) -> ThreadId {
    scheduler.add(class, Affinity::ANY, None, None).unwrap()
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
    scheduler.set_online(0, own_core(0));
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
    let pinned = scheduler
        .add(Class::Critical, Affinity::only(1), None, None)
        .unwrap();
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

/// Avvisa i processori come fa il kernel, finché non resta nulla da cambiare.
fn settle(scheduler: &mut Small) {
    for _ in 0..100 {
        let Some(processor) = scheduler.processor_to_notify() else {
            return;
        };
        scheduler.switch(processor, Leave::Preempted, 0, 0);
    }
    panic!("i processori continuano ad avvisarsi");
}

fn busy(scheduler: &Small) -> Vec<usize> {
    (0..4)
        .filter(|processor| scheduler.running(*processor).is_some())
        .collect()
}

#[test]
fn threads_spread_over_free_cores() {
    // Due core con due processori ciascuno: 0 e 1, 2 e 3.
    let mut scheduler = Small::new();
    for processor in 0..4 {
        scheduler.set_online(processor, own_core(processor / 2));
    }
    let first = add(&mut scheduler, Class::Interactive);
    settle(&mut scheduler);
    let second = add(&mut scheduler, Class::Interactive);
    settle(&mut scheduler);
    assert_eq!(busy(&scheduler), [0, 2]);
    // Con i core tutti occupati si usano anche gli altri processori.
    let third = add(&mut scheduler, Class::Interactive);
    settle(&mut scheduler);
    assert_eq!(busy(&scheduler), [0, 1, 2]);
    assert_eq!(scheduler.running(1), Some(third));

    // Quando un core si libera, chi divideva l'altro lo raggiunge alla fine del turno.
    assert_eq!(scheduler.running(2), Some(second));
    scheduler.switch(2, Leave::Waiting, 0, 0);
    assert_eq!(scheduler.switch(1, Leave::TurnEnded, 0, 0), None);
    assert_eq!(scheduler.processor_to_notify(), Some(2));
    settle(&mut scheduler);
    assert_eq!(scheduler.running(2), Some(third));
    // Nessun altro vantaggio: ognuno resta dov'è.
    assert_eq!(scheduler.switch(0, Leave::TurnEnded, 0, 0), Some(first));
}

#[test]
fn the_class_chooses_the_kind_of_core() {
    // Il primo processore è lento, il secondo è veloce.
    let mut scheduler = Small::new();
    for processor in 0..2 {
        let place = Place {
            is_efficient: processor == 0,
            ..own_core(processor)
        };
        scheduler.set_online(processor, place);
    }
    let interactive = add(&mut scheduler, Class::Interactive);
    settle(&mut scheduler);
    assert_eq!(scheduler.running(1), Some(interactive));
    let background = add(&mut scheduler, Class::Background);
    settle(&mut scheduler);
    assert_eq!(scheduler.running(0), Some(background));
    // Il tipo di core non lascia nessuno in attesa: un secondo thread urgente usa quello lento.
    scheduler.switch(0, Leave::Waiting, 0, 0);
    let other = add(&mut scheduler, Class::Interactive);
    settle(&mut scheduler);
    assert_eq!(scheduler.running(0), Some(other));
}

#[test]
fn waking_threads_stay_near_their_memory() {
    let mut scheduler = Small::new();
    for processor in 0..4 {
        let place = Place {
            node: processor as u32 % 2,
            ..own_core(processor)
        };
        scheduler.set_online(processor, place);
    }
    let thread = scheduler
        .add(Class::Interactive, Affinity(0b1010), None, None)
        .unwrap();
    settle(&mut scheduler);
    assert_eq!(scheduler.running(1), Some(thread));
    scheduler.switch(1, Leave::Waiting, 0, 0);
    let pinned = scheduler.add(Class::Interactive, Affinity::only(1), None, None);
    settle(&mut scheduler);
    assert_eq!(scheduler.running(1), pinned.ok());
    // Il suo processore è occupato: lo sostituisce quello dello stesso nodo.
    scheduler.wake(thread);
    assert_eq!(scheduler.processor_to_notify(), Some(3));
}

/// Con qualsiasi disposizione dei processori, nessuno resta senza lavoro se un thread può usarlo.
#[test]
fn no_processor_idles_while_threads_wait() {
    const CLASSES: [Class; 4] = [
        Class::Realtime,
        Class::Interactive,
        Class::Background,
        Class::Idle,
    ];
    let mut state = 1_u64;
    let mut random = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as usize % limit
    };
    for _ in 0..500 {
        let mut scheduler = Small::new();
        for processor in 0..4 {
            let place = Place {
                core: random(3) as u32,
                cache: random(2) as u32,
                node: random(2) as u32,
                is_efficient: random(2) == 0,
            };
            scheduler.set_online(processor, place);
        }
        let mut threads = Vec::new();
        for step in 0..100_u64 {
            match random(4) {
                0 if threads.len() < 8 => {
                    let affinity = Affinity(1 + random(15) as u64);
                    let class = CLASSES[random(4)];
                    threads.push(scheduler.add(class, affinity, None, None).unwrap());
                }
                1 if !threads.is_empty() => scheduler.wake(threads[random(threads.len())]),
                kind => {
                    let leave = [Leave::Waiting, Leave::TurnEnded][kind % 2];
                    scheduler.switch(random(4), leave, step * SLICE, SLICE);
                }
            }
            settle(&mut scheduler);
            for processor in (0..4).filter(|index| scheduler.running(*index).is_none()) {
                assert!(
                    !scheduler.threads.iter().flatten().any(
                        |thread| scheduler.can_run(thread) && thread.affinity.allows(processor)
                    ),
                    "processore {processor} fermo con un thread pronto"
                );
            }
        }
    }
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
    assert_eq!(
        scheduler.add(Class::Idle, Affinity::ANY, None, None),
        Err(Full)
    );
}

const UNLIMITED: Limits = Limits {
    threads: usize::MAX,
    time: None,
};

/// Il primo thread di un nuovo gruppo.
fn add_group(scheduler: &mut Small, parent: Option<GroupId>, limits: Limits) -> ThreadId {
    let result = scheduler.add(Class::Interactive, Affinity::ANY, parent, Some(limits));
    result.unwrap()
}

/// Un altro thread nel gruppo di `first`.
fn join(scheduler: &mut Small, first: ThreadId) -> Result<ThreadId, Full> {
    let group = scheduler.group(first);
    scheduler.add(Class::Interactive, Affinity::ANY, group, None)
}

#[test]
fn a_group_counts_as_one_thread() {
    for processors in 1..=2 {
        let mut scheduler = scheduler(processors);
        // Con due processori serve un altro thread perché il tempo sia conteso.
        let mut single: Vec<_> = (0..processors)
            .map(|_| add(&mut scheduler, Class::Interactive))
            .collect();
        let first = add_group(&mut scheduler, None, UNLIMITED);
        for _ in 0..5 {
            join(&mut scheduler, first).unwrap();
        }
        // Un gruppo interno non aumenta la quota di quello che lo contiene.
        let group = scheduler.group(first);
        for _ in 0..3 {
            add_group(&mut scheduler, group, UNLIMITED);
        }
        let turns = 4000;
        run(&mut scheduler, processors, turns);
        let expected = turns * processors as u64 / (processors as u64 + 1);
        for thread in single.drain(..) {
            let share = used(&scheduler, thread);
            assert!(share.abs_diff(expected) < 20, "{share}, atteso {expected}");
        }
    }
}

#[test]
fn groups_and_processors_remember_the_time_used() {
    let mut scheduler = scheduler(1);
    let first = add_group(&mut scheduler, None, UNLIMITED);
    let group = scheduler.group(first);
    let inner = add_group(&mut scheduler, group, UNLIMITED);
    scheduler.switch(0, Leave::TurnEnded, 0, 0);
    // Più di una finestra.
    run(&mut scheduler, 1, 100);
    assert_eq!(scheduler.used_by_group(first), Some(100 * SLICE));
    assert_eq!(scheduler.used_by_group(inner), scheduler.used(inner));
    assert_eq!(scheduler.processors(), (1, 100 * SLICE));
}

#[test]
fn a_waiting_group_leaves_its_time() {
    let mut scheduler = scheduler(1);
    let first = add_group(&mut scheduler, None, UNLIMITED);
    let second = join(&mut scheduler, first).unwrap();
    let single = add(&mut scheduler, Class::Interactive);
    // Restano in due, uno per parte.
    while scheduler.switch(0, Leave::TurnEnded, 0, 0) != Some(second) {}
    scheduler.switch(0, Leave::Waiting, 0, 0);
    run(&mut scheduler, 1, 1000);
    assert!((498..=502).contains(&used(&scheduler, first)));
    assert!((498..=502).contains(&used(&scheduler, single)));
}

#[test]
fn time_limits_hold_on_every_processor() {
    let mut scheduler = scheduler(4);
    // Mezzo processore in tutto, ma un gruppo interno può usarne solo un quinto.
    let limits = |time| Limits {
        threads: 8,
        time: Some(time),
    };
    let outer = add_group(&mut scheduler, None, limits(WINDOW / 2));
    let group = scheduler.group(outer);
    let mut threads: Vec<_> = (0..3)
        .map(|_| join(&mut scheduler, outer).unwrap())
        .collect();
    let inner = add_group(&mut scheduler, group, limits(WINDOW / 5));
    let turns = 100 * WINDOW / SLICE;
    run(&mut scheduler, 4, turns);
    threads.extend([outer, inner]);
    let time: u64 = threads.iter().map(|id| used(&scheduler, *id)).sum();
    // L'eccesso di una finestra si sconta nella successiva.
    assert!(time.abs_diff(turns / 2) <= 8, "{time} di {turns}");
    assert!(used(&scheduler, inner) <= turns / 5 + 4);

    // Il resto del tempo resta agli altri.
    let other = add(&mut scheduler, Class::Idle);
    for turn in 1..=100 {
        scheduler.switch(0, Leave::TurnEnded, (turns + turn) * SLICE, SLICE);
    }
    assert!(used(&scheduler, other) >= 49);
}

#[test]
fn an_exhausted_group_resumes_with_the_next_window() {
    let mut scheduler = scheduler(1);
    let limits = Limits {
        threads: 1,
        time: Some(SLICE / 2),
    };
    let thread = add_group(&mut scheduler, None, limits);
    assert_eq!(scheduler.next_choice(0, 0), None);
    assert_eq!(scheduler.switch(0, Leave::Preempted, 0, 0), Some(thread));
    // Il turno finisce insieme al tempo concesso.
    assert_eq!(scheduler.next_choice(0, 0), Some(SLICE / 2));
    let now = SLICE / 2;
    assert_eq!(scheduler.switch(0, Leave::Waiting, now, now), None);
    assert_eq!(scheduler.next_choice(0, now), Some(WINDOW));
    // Anche un risveglio attende.
    scheduler.wake(thread);
    assert_eq!(scheduler.processor_to_notify(), None);
    assert_eq!(scheduler.switch(0, Leave::Preempted, WINDOW - 1, 0), None);
    assert_eq!(
        scheduler.switch(0, Leave::Preempted, WINDOW, 0),
        Some(thread)
    );
    scheduler.switch(0, Leave::Waiting, WINDOW, 0);
    assert_eq!(scheduler.next_choice(0, WINDOW), None);
}

#[test]
fn thread_limits_include_inner_groups() {
    let mut scheduler = scheduler(1);
    let limits = |threads| Limits {
        threads,
        time: None,
    };
    let outer = add_group(&mut scheduler, None, limits(4));
    let group = scheduler.group(outer);
    let inner = add_group(&mut scheduler, group, limits(2));
    join(&mut scheduler, inner).unwrap();
    assert_eq!(join(&mut scheduler, inner), Err(Full), "limite interno");
    join(&mut scheduler, outer).unwrap();
    assert_eq!(join(&mut scheduler, outer), Err(Full), "limite esterno");
    let more = Some(limits(100));
    let result = scheduler.add(Class::Idle, Affinity::ANY, group, more);
    assert_eq!(result, Err(Full), "un gruppo interno non aumenta il limite");
    add(&mut scheduler, Class::Idle);

    // Un thread terminato lascia il posto prima di essere rimosso.
    while scheduler.switch(0, Leave::TurnEnded, 0, 0) != Some(inner) {}
    scheduler.switch(0, Leave::Ended, 0, 0);
    assert!(join(&mut scheduler, outer).is_ok());
}

#[test]
fn groups_end_with_their_last_thread() {
    let mut scheduler = scheduler(1);
    let end = |scheduler: &mut Small, id| {
        while scheduler.switch(0, Leave::TurnEnded, 0, 0) != Some(id) {}
        scheduler.switch(0, Leave::Ended, 0, 0);
        assert!(scheduler.remove(id));
    };
    for _ in 0..100 {
        let outer = add_group(&mut scheduler, None, UNLIMITED);
        let group = scheduler.group(outer);
        let inner = add_group(&mut scheduler, group, UNLIMITED);
        assert_ne!(scheduler.group(inner), group);
        // Il gruppo esterno resta finché ne contiene un altro.
        end(&mut scheduler, outer);
        join(&mut scheduler, inner).unwrap();
        end(&mut scheduler, inner);
        let last = scheduler.running(0).or_else(|| scheduler.at(0)).unwrap();
        end(&mut scheduler, last);
        assert!((0..16).all(|slot| scheduler.at(slot).is_none()));
        assert!(scheduler.groups.is_empty());
    }

    let mut group = None;
    for _ in 0..MAX_DEPTH {
        let thread = add_group(&mut scheduler, group, UNLIMITED);
        group = scheduler.group(thread);
    }
    let result = scheduler.add(Class::Idle, Affinity::ANY, group, Some(UNLIMITED));
    assert_eq!(result, Err(Full));
}

#[test]
fn performance_leaves_less_to_the_background_but_not_nothing() {
    let mut shares = Vec::new();
    for policy in [Policy::BALANCED, Policy::PERFORMANCE, Policy::EFFICIENCY] {
        let mut scheduler = scheduler(1);
        scheduler.set_policy(policy);
        let interactive = add(&mut scheduler, Class::Interactive);
        let background = add(&mut scheduler, Class::Background);
        let idle = add(&mut scheduler, Class::Idle);
        run(&mut scheduler, 1, 10_000);
        assert!(used(&scheduler, idle) > 30, "{policy:?}");
        let [interactive, background] = [interactive, background].map(|id| used(&scheduler, id));
        shares.push((interactive + background / 2) / background);
    }
    assert_eq!(shares, [8, 32, 8]);
}

/// Processori sempre occupati finché c'è qualcosa da eseguire, che tornano a scegliere quando lo chiede lo scheduler.
fn follow(scheduler: &mut Small, processors: usize, time: Range<u64>) {
    let mut since = [time.start; 4];
    let mut choices = [time.start; 4];
    loop {
        let next = (0..processors).min_by_key(|index| choices[*index]).unwrap();
        let now = choices[next];
        if now >= time.end {
            return;
        }
        scheduler.switch(next, Leave::TurnEnded, now, now - since[next]);
        since[next] = now;
        let choice = scheduler.next_choice(next, now).unwrap_or(u64::MAX);
        assert!(choice > now);
        choices[next] = choice;
        // Un processore avvisato sceglie subito, come nel kernel.
        if let Some(other) = scheduler.processor_to_notify() {
            choices[other] = choices[other].min(now);
        }
    }
}

#[test]
fn efficiency_limits_the_background_even_on_free_processors() {
    let mut scheduler = scheduler(2);
    scheduler.set_policy(Policy::EFFICIENCY);
    for class in [Class::Background, Class::Background, Class::Idle] {
        add(&mut scheduler, class);
    }
    follow(&mut scheduler, 2, 0..100 * WINDOW);
    let (_, busy) = scheduler.processors();
    // Un quarto di due processori.
    let share = busy / (100 * WINDOW / 100);
    assert!((48..=52).contains(&share), "{share}");
    let threads: Vec<_> = (0..3).filter_map(|slot| scheduler.at(slot)).collect();
    assert!(threads.iter().all(|id| used(&scheduler, *id) > 10));
}

#[test]
fn a_limited_background_does_not_catch_up() {
    let mut scheduler = scheduler(1);
    scheduler.set_policy(Policy::EFFICIENCY);
    let interactive = add(&mut scheduler, Class::Interactive);
    // Senza il limite riceverebbero metà del tempo.
    let background = [(); 8].map(|()| add(&mut scheduler, Class::Background));
    run(&mut scheduler, 1, 5000);
    let before = used(&scheduler, interactive);
    assert!((3700..=3800).contains(&before), "{before}");

    // Con un altro profilo l'attesa accumulata non esclude chi usa il computer.
    scheduler.set_policy(Policy::BALANCED);
    for turn in 5001..=5100 {
        scheduler.switch(0, Leave::TurnEnded, turn * SLICE, SLICE);
    }
    let gained = used(&scheduler, interactive) - before;
    assert!((40..=60).contains(&gained), "{gained}");
    assert!(background.iter().all(|id| used(&scheduler, *id) > 0));
}

#[test]
fn a_contended_background_stays_below_its_limit() {
    const PHASE: u64 = 30 * WINDOW;
    for processors in [1, 2] {
        let mut scheduler = scheduler(processors);
        scheduler.set_policy(Policy::EFFICIENCY);
        let background = [(); 2].map(|()| add(&mut scheduler, Class::Background));
        follow(&mut scheduler, processors, 0..PHASE);
        let time = |scheduler: &Small| -> u64 {
            let times = background.iter().map(|id| scheduler.used(*id).unwrap());
            times.sum()
        };
        let before = time(&scheduler);
        for _ in 0..2 {
            add(&mut scheduler, Class::Interactive);
        }
        follow(&mut scheduler, processors, PHASE..2 * PHASE);
        // Un nono, come con il profilo predefinito: il limite è più alto e non toglie altro.
        let share = (time(&scheduler) - before) * 1000 / (PHASE * processors as u64);
        assert!((100..=120).contains(&share), "{processors}: {share}");
    }
}

/// Tempo di ogni thread, in centesimi di quello di tutti, dopo molti turni su un processore.
fn shares(scheduler: &mut Small, threads: &[ThreadId]) -> Vec<u64> {
    const TURNS: u64 = 10_000;
    let before: Vec<_> = threads.iter().map(|id| used(scheduler, *id)).collect();
    run(scheduler, 1, TURNS);
    let times = threads.iter().zip(before);
    times
        .map(|(id, before)| (used(scheduler, *id) - before + TURNS / 200) / (TURNS / 100))
        .collect()
}

#[test]
fn gaming_favors_the_application_in_use() {
    let mut scheduler = scheduler(1);
    // Come nel sistema: applicazioni dentro una sessione, che si divide il tempo con un servizio.
    let session = add_group(&mut scheduler, None, UNLIMITED);
    while scheduler.switch(0, Leave::TurnEnded, 0, 0) != Some(session) {}
    scheduler.switch(0, Leave::Waiting, 0, 0);
    let group = scheduler.group(session);
    let [first, second] = [(); 2].map(|()| add_group(&mut scheduler, group, UNLIMITED));
    let service = add_group(&mut scheduler, None, UNLIMITED);
    let threads = [first, second, service];
    scheduler.set_foreground(Some(first));
    assert_eq!(shares(&mut scheduler, &threads), [25, 25, 50]);
    scheduler.set_policy(Policy::GAMING);
    assert_eq!(shares(&mut scheduler, &threads), [40, 10, 50]);
    // La preferenza segue la finestra, e finisce quando non è più di nessuna applicazione.
    scheduler.set_foreground(Some(second));
    assert_eq!(shares(&mut scheduler, &threads), [10, 40, 50]);
    // La sessione ha un gruppo, ma non è un'applicazione: chi vi lavora senza un gruppo proprio non la favorisce.
    let desktop = scheduler
        .add_descendant(Class::Interactive, Affinity::ANY, group)
        .unwrap();
    scheduler.set_foreground(Some(desktop));
    let threads = [first, second, service, desktop];
    assert_eq!(shares(&mut scheduler, &threads), [17, 17, 50, 17]);
    // Con un altro profilo non conta.
    scheduler.set_foreground(Some(first));
    scheduler.set_policy(Policy::BALANCED);
    assert_eq!(shares(&mut scheduler, &threads), [17, 17, 50, 17]);
}

#[test]
fn an_ended_application_leaves_no_preference() {
    let mut scheduler = scheduler(1);
    scheduler.set_policy(Policy::GAMING);
    let first = add_group(&mut scheduler, None, UNLIMITED);
    scheduler.set_foreground(Some(first));
    scheduler.switch(0, Leave::TurnEnded, 0, 0);
    scheduler.switch(0, Leave::Ended, 0, 0);
    assert!(scheduler.remove(first));
    // I nuovi gruppi prendono anche il posto di quello finito.
    let threads = [(); 2].map(|()| add_group(&mut scheduler, None, UNLIMITED));
    assert_eq!(shares(&mut scheduler, &threads), [50, 50]);
    scheduler.set_foreground(Some(first));
    assert_eq!(shares(&mut scheduler, &threads), [50, 50]);
}

#[test]
fn creative_counts_the_threads_that_work() {
    let mut scheduler = scheduler(1);
    let render = add_group(&mut scheduler, None, UNLIMITED);
    let mut threads = std::vec![render];
    threads.extend([(); 5].map(|()| join(&mut scheduler, render).unwrap()));
    let single = add_group(&mut scheduler, None, UNLIMITED);
    threads.push(single);
    assert_eq!(shares(&mut scheduler, &threads)[6], 50);
    scheduler.set_policy(Policy::CREATIVE);
    // Sei thread, ma non più di quattro parti contro una.
    assert_eq!(shares(&mut scheduler, &threads)[6], 20);

    // Il lavoro in secondo piano non guadagna nulla avviando più thread.
    let copy = scheduler.add(Class::Background, Affinity::ANY, None, Some(UNLIMITED));
    let copy = copy.unwrap();
    let group = scheduler.group(copy);
    let mut copies = std::vec![copy];
    for _ in 0..3 {
        let thread = scheduler.add(Class::Background, Affinity::ANY, group, None);
        copies.push(thread.unwrap());
    }
    let used: u64 = shares(&mut scheduler, &copies).iter().sum();
    // Un ottavo di parte, contro cinque.
    assert!((2..=4).contains(&used), "{used}");
}

#[test]
fn development_protects_an_application_from_its_own_programs() {
    let mut scheduler = scheduler(1);
    let editor = add_group(&mut scheduler, None, UNLIMITED);
    let group = scheduler.group(editor);
    let mut threads = std::vec![editor];
    threads.extend([(); 8].map(|()| {
        let compiler = scheduler.add_descendant(Class::Interactive, Affinity::ANY, group);
        compiler.unwrap()
    }));
    let other = add_group(&mut scheduler, None, UNLIMITED);
    threads.push(other);
    let before = shares(&mut scheduler, &threads);
    assert_eq!((before[0], before[9]), (6, 50));
    scheduler.set_policy(Policy::DEVELOPMENT);
    let after = shares(&mut scheduler, &threads);
    // Metà del tempo dell'applicazione è suo, e nessuna compilazione si ferma. Le altre applicazioni non cambiano.
    assert_eq!((after[0], after[9]), (25, 50));
    assert!(after[1..9].iter().all(|share| *share == 3), "{after:?}");
}

#[test]
fn free_processors_are_never_wasted_by_a_profile() {
    for policy in [Policy::GAMING, Policy::CREATIVE, Policy::DEVELOPMENT] {
        let mut scheduler = scheduler(4);
        scheduler.set_policy(policy);
        let first = add_group(&mut scheduler, None, UNLIMITED);
        scheduler.set_foreground(Some(first));
        let group = scheduler.group(first);
        for _ in 0..3 {
            scheduler
                .add_descendant(Class::Interactive, Affinity::ANY, group)
                .unwrap();
        }
        let second = add_group(&mut scheduler, None, UNLIMITED);
        follow(&mut scheduler, 4, 0..10 * WINDOW);
        let (_, busy) = scheduler.processors();
        assert!(busy > 39 * WINDOW, "{policy:?}: {busy}");
        assert!(used(&scheduler, second) > 0);
    }
}

#[test]
fn weights_survive_any_sequence_of_events() {
    let mut scheduler = scheduler(2);
    let policies = [
        Policy::BALANCED,
        Policy::GAMING,
        Policy::CREATIVE,
        Policy::DEVELOPMENT,
    ];
    let outer = add_group(&mut scheduler, None, UNLIMITED);
    let inner = add_group(&mut scheduler, None, UNLIMITED);
    let group = scheduler.group(outer);
    let mut threads = std::vec![outer, inner];
    threads.push(add_group(&mut scheduler, group, UNLIMITED));
    let class = Class::Interactive;
    threads.push(
        scheduler
            .add_descendant(class, Affinity::ANY, group)
            .unwrap(),
    );
    let mut state = 1_u32;
    let mut random = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize % limit
    };
    for turn in 0..20_000 {
        match random(6) {
            0 => scheduler.set_policy(policies[random(4)]),
            1 => scheduler.set_foreground(threads.get(random(5)).copied()),
            2 => scheduler.wake(threads[random(4)]),
            _ => {
                let leave = [Leave::Waiting, Leave::TurnEnded, Leave::Preempted][random(3)];
                scheduler.switch(random(2), leave, turn * SLICE, SLICE);
            }
        }
    }
    // Tutti finiscono: i conti devono tornare a zero.
    for id in &threads {
        scheduler.wake(*id);
        for _ in 0..100 {
            if scheduler.running(0) == Some(*id) || scheduler.running(1) == Some(*id) {
                break;
            }
            for processor in 0..2 {
                scheduler.switch(processor, Leave::Waiting, 0, 0);
            }
            scheduler.wake(*id);
        }
        let processor = usize::from(scheduler.running(0) != Some(*id));
        assert_eq!(scheduler.running(processor), Some(*id));
        scheduler.switch(processor, Leave::Ended, 0, 0);
        assert!(scheduler.remove(*id));
    }
    assert!(scheduler.groups.is_empty());
}
