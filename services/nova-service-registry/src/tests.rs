use nova_supervision::MAX_FAILURES;

use super::*;

const NOW: Duration = Duration::from_secs(100);
const SECOND: Duration = Duration::from_secs(1);

type Services = Registry<(), ()>;

fn definition(name: &'static str, dependencies: &'static str) -> Definition<'static> {
    Definition {
        dependencies,
        ..Definition::new(name, 1)
    }
}

fn on_demand(name: &'static str, dependencies: &'static str) -> Definition<'static> {
    Definition {
        activation: Activation::OnDemand,
        ..definition(name, dependencies)
    }
}

fn supervised(name: &'static str) -> Definition<'static> {
    Definition {
        response_limit: 1000,
        ..Definition::new(name, 1)
    }
}

fn define(definitions: &[Definition<'_>]) -> Services {
    let mut services = Services::default();
    for definition in definitions {
        services.define(definition, ()).unwrap();
    }
    services
}

/// Avvia tutto ciò che può partire, nell'ordine restituito.
fn start_all(services: &mut Services, now: Duration) -> Vec<usize> {
    let mut started = Vec::new();
    while let Some(step) = services.step(now) {
        let Step::Start(index) = step else {
            panic!("{step:?}");
        };
        services.started(index, (), now);
        started.push(index);
    }
    started
}

#[test]
fn definitions_are_checked() {
    let mut services = define(&[definition("a", "")]);
    for (definition, refusal) in [
        (definition("a", ""), Refusal::Duplicate),
        (definition("b", "c"), Refusal::Dependency),
        // Una dipendenza da sé stessi sarebbe un ciclo.
        (definition("b", "b"), Refusal::Dependency),
        (definition("B", ""), Refusal::Invalid),
    ] {
        assert_eq!(services.define(&definition, ()), Err(refusal));
    }
    assert_eq!(services.count(), 1);
    for index in 1..MAX_SERVICES {
        let name = alloc::format!("s{index}");
        services.define(&Definition::new(&name, 1), ()).unwrap();
    }
    let extra = services.define(&definition("altro", ""), ());
    assert_eq!(extra, Err(Refusal::Limit));
}

#[test]
fn a_service_waits_for_its_dependencies() {
    let mut services = define(&[
        supervised("a"),
        definition("b", "a"),
        definition("c", "b a"),
    ]);
    assert_eq!(start_all(&mut services, NOW), [0]);
    assert!(!services.is_ready(0));
    // Chi attende una dipendenza non ha una scadenza.
    assert_eq!(services.deadline(), Some(NOW + SECOND));
    assert!(services.set_ready(0, NOW));
    assert!(!services.set_ready(0, NOW));
    assert_eq!(start_all(&mut services, NOW), [1, 2]);
    assert!(services.may_use(2, 0) && services.may_use(2, 1) && services.may_use(1, 0));
    assert!(!services.may_use(0, 1) && !services.may_use(1, 2) && !services.may_use(1, 1));
}

#[test]
fn a_completed_dependency_is_enough() {
    let mut services = define(&[supervised("preparazione"), definition("b", "preparazione")]);
    assert_eq!(start_all(&mut services, NOW), [0]);
    assert_eq!(services.ended(0, true, NOW), Verdict::Completed);
    assert_eq!(start_all(&mut services, NOW), [1]);
    assert!(!services.request(0));
}

#[test]
fn an_optional_dependency_is_awaited_only_while_it_can_start() {
    let once = Definition {
        restart: Restart::Never,
        ..supervised("a")
    };
    let mut services = define(&[once, definition("b", "a?"), definition("c", "assente?")]);
    // Chi non trova l'altro servizio parte subito.
    assert_eq!(start_all(&mut services, NOW), [0, 2]);
    assert!(services.may_use(1, 0));
    assert_eq!(services.ended(0, false, NOW), Verdict::Abandoned);
    assert_eq!(start_all(&mut services, NOW), [1]);

    let mut services = define(&[supervised("a"), definition("b", "a?")]);
    assert_eq!(start_all(&mut services, NOW), [0]);
    assert!(services.set_ready(0, NOW));
    assert_eq!(start_all(&mut services, NOW), [1]);
}

#[test]
fn an_abandoned_dependency_stops_who_waits() {
    let once = Definition {
        restart: Restart::Never,
        ..supervised("a")
    };
    let mut services = define(&[once, definition("b", "a"), definition("c", "b")]);
    assert_eq!(start_all(&mut services, NOW), [0]);
    assert_eq!(services.ended(0, false, NOW), Verdict::Abandoned);
    assert_eq!(services.step(NOW), Some(Step::Orphan(1)));
    assert_eq!(services.step(NOW), Some(Step::Orphan(2)));
    assert_eq!(services.step(NOW), None);
    assert!(!services.request(2));
}

#[test]
fn who_is_running_survives_its_dependency() {
    let mut services = define(&[definition("a", ""), definition("b", "a")]);
    assert_eq!(start_all(&mut services, NOW), [0, 1]);
    assert!(matches!(services.ended(0, false, NOW), Verdict::Retry(_)));
    assert!(services.running(1).is_some());
    assert_eq!(start_all(&mut services, NOW + SECOND), [0]);
}

#[test]
fn services_on_demand_start_with_what_they_need() {
    let mut services = define(&[on_demand("a", ""), on_demand("b", "a"), on_demand("c", "")]);
    assert_eq!(services.step(NOW), None);
    assert!(services.request(1));
    assert_eq!(start_all(&mut services, NOW), [0, 1]);

    // Una dipendenza che si è fermata riparte con chi ne ha bisogno.
    assert_eq!(services.ended(0, true, NOW), Verdict::Idle);
    assert_eq!(services.ended(1, true, NOW), Verdict::Idle);
    assert_eq!(services.step(NOW), None);
    assert!(services.request(1));
    assert_eq!(start_all(&mut services, NOW), [0, 1]);
    assert!(matches!(services.ended(1, false, NOW), Verdict::Retry(_)));
    assert_eq!(services.ended(0, true, NOW), Verdict::Idle);
    assert_eq!(start_all(&mut services, NOW + SECOND), [0, 1]);
}

#[test]
fn failures_delay_and_then_stop_a_service() {
    let mut services = define(&[definition("a", "")]);
    let mut now = NOW;
    for _ in 1..MAX_FAILURES {
        assert_eq!(start_all(&mut services, now), [0]);
        let Verdict::Retry(delay) = services.ended(0, false, now) else {
            panic!("servizio abbandonato troppo presto");
        };
        assert_eq!(services.step(now), None);
        assert_eq!(services.deadline(), Some(now + delay));
        // Una scadenza passata resta valida: il tempo scorre anche tra un controllo e l'attesa.
        now += delay + SECOND;
        assert_eq!(services.deadline(), Some(now - SECOND));
    }
    // Anche un avvio non riuscito conta come interruzione.
    assert_eq!(services.step(now), Some(Step::Start(0)));
    assert_eq!(services.ended(0, false, now), Verdict::Abandoned);
    assert_eq!(services.deadline(), None);
}

#[test]
fn resources_arrive_before_the_start() {
    let needy = Definition {
        has_resources: true,
        ..Definition::new("a", 1)
    };
    let mut services = define(&[needy]);
    assert_eq!(services.step(NOW), Some(Step::Prepare(0)));
    assert!(services.is_preparing(0));
    assert_eq!(services.step(NOW), None);
    let limit = services.deadline().unwrap();
    assert_eq!(services.step(limit), Some(Step::Unprepared(0)));
    assert!(matches!(services.ended(0, false, limit), Verdict::Retry(_)));
    // A ogni avvio le risorse sono nuove.
    assert_eq!(services.step(limit + SECOND), Some(Step::Prepare(0)));
    services.started(0, (), limit);
    assert!(services.is_ready(0) && !services.is_preparing(0));
}

#[test]
fn silent_services_are_found() {
    let mut services = define(&[supervised("a")]);
    start_all(&mut services, NOW);
    assert_eq!(services.check(0, NOW), Check::Fine);
    // Un messaggio qualsiasi prima di essere pronto non basta.
    services.set_alive(0);
    assert_eq!(services.check(0, NOW + SECOND), Check::Silent);
    assert_eq!(services.check(0, NOW + SECOND), Check::Fine);
    services.ended(0, false, NOW + SECOND);

    let mut now = NOW + 2 * SECOND;
    start_all(&mut services, now);
    services.set_ready(0, now);
    for _ in 0..3 {
        now = services.deadline().unwrap();
        assert_eq!(services.check(0, now), Check::Ask);
        assert_eq!(services.check(0, now), Check::Fine);
        services.set_alive(0);
    }
    now = services.deadline().unwrap();
    assert_eq!(services.check(0, now), Check::Ask);
    now = services.deadline().unwrap();
    assert_eq!(services.check(0, now), Check::Silent);
    assert!(!services.is_ready(0));
}

#[test]
fn who_closes_the_channel_must_end() {
    let mut services = define(&[supervised("a"), definition("b", "")]);
    start_all(&mut services, NOW);
    services.set_ready(0, NOW);
    for index in [0, 1] {
        services.set_closed(index, NOW);
    }
    // Il secondo non invia messaggi, quindi il canale non gli serve.
    assert!(!services.is_ready(0) && services.is_ready(1));
    assert_eq!(services.check(0, NOW), Check::Fine);
    assert_eq!(services.check(0, NOW + SECOND), Check::Silent);
    assert_eq!(services.check(1, NOW + SECOND), Check::Fine);
}
