use nova_update_search_control::Failure;

use super::*;

const NOW: Duration = Duration::from_secs(100);
const DATE: u64 = 1_800_000_000;
const DAY: u64 = INTERVAL.as_secs();
const FOUND: Found = Found {
    version: [1, 1, 0],
    length: 50,
};
const FAILED: Outcome = Outcome::Failed(Failure::Network);

fn control(choice: Choice) -> Control {
    let saved = Saved {
        choice,
        ..Saved::default()
    };
    Control::new(saved, true)
}

fn ask(control: &mut Control, request: Request) -> Reply {
    control.answer(&request, |_| Ok(()))
}

#[test]
fn nothing_is_searched_without_consent() {
    for choice in [Choice::Unasked, Choice::Off] {
        assert_eq!(control(choice).next(DATE, NOW), Next::Wait(LONGEST));
    }
    let mut control = Control::new(
        Saved {
            choice: Choice::Daily,
            ..Saved::default()
        },
        false,
    );
    assert_eq!(control.next(DATE, NOW), Next::Wait(LONGEST));
    assert_eq!(ask(&mut control, Request::Search), Reply::Refused);
}

#[test]
fn consent_starts_one_search_a_day() {
    let mut control = control(Choice::Unasked);
    assert_eq!(ask(&mut control, Request::SetDaily(true)), Reply::Accepted);
    assert_eq!(control.next(DATE, NOW), Next::Do(Job::Search));
    let saved = control.searched(Published::Nothing, DATE);
    control.finish(Outcome::Latest, NOW);
    assert_eq!((saved.choice, saved.last), (Choice::Daily, Some(DATE)));
    assert_eq!(control.next(DATE + 1, NOW), Next::Wait(LONGEST));
    let last = Duration::from_secs(5);
    assert_eq!(control.next(DATE + DAY - 5, NOW), Next::Wait(last));

    // Vale anche per la sessione successiva, e se l'ora è tornata indietro.
    for date in [DATE + DAY, DATE - 1] {
        let mut control = Control::new(saved, true);
        assert_eq!(control.next(date, NOW), Next::Do(Job::Search));
    }
    assert_eq!(ask(&mut control, Request::SetDaily(false)), Reply::Accepted);
    assert_eq!(control.next(DATE + DAY, NOW), Next::Wait(LONGEST));
}

#[test]
fn an_unsaved_choice_is_refused() {
    let mut control = control(Choice::Unasked);
    let reply = control.answer(&Request::SetDaily(true), |_| {
        Err(io::ErrorKind::StorageFull.into())
    });
    assert_eq!(reply, Reply::Refused);
    assert_eq!(control.state().choice, Choice::Unasked);
}

#[test]
fn failures_wait_longer_and_longer() {
    let mut control = control(Choice::Daily);
    let mut now = NOW;
    for wait in [1, 2, 4, 8, 16, 32, 60, 60] {
        assert_eq!(control.next(DATE, now), Next::Do(Job::Search));
        control.finish(FAILED, now);
        let wait = Duration::from_secs(wait * 60);
        assert_eq!(control.next(DATE, now), Next::Wait(wait));
        now += wait;
    }
    // L'utente non deve attendere.
    control.finish(FAILED, now);
    assert_eq!(ask(&mut control, Request::Search), Reply::Accepted);
    assert_eq!(control.next(DATE, now), Next::Do(Job::Search));
}

#[test]
fn the_user_can_search_even_when_the_daily_one_is_off() {
    let mut control = control(Choice::Off);
    assert_eq!(ask(&mut control, Request::Search), Reply::Accepted);
    assert_eq!(control.state().activity, Activity::Searching);
    assert_eq!(ask(&mut control, Request::Search), Reply::Busy);
    assert_eq!(control.next(DATE, NOW), Next::Do(Job::Search));
    assert_eq!(ask(&mut control, Request::Search), Reply::Busy);
    control.finish(FAILED, NOW);
    assert_eq!(control.next(DATE, NOW), Next::Wait(LONGEST));
}

#[test]
fn an_installation_needs_a_version_and_can_stop() {
    let mut control = control(Choice::Off);
    let install = Request::Install([3; 16]);
    assert_eq!(ask(&mut control, install), Reply::Refused);
    let saved = control.searched(Published::New(FOUND), DATE);
    assert_eq!(saved.found, Some(FOUND));

    // Un'interruzione precedente non conta.
    assert_eq!(ask(&mut control, Request::Cancel), Reply::Accepted);
    assert_eq!(ask(&mut control, install), Reply::Accepted);
    assert_eq!(control.next(DATE, NOW), Next::Do(Job::Install([3; 16])));
    assert!(control.advance(10, 50));
    let activity = Activity::Installing {
        done: 10,
        total: 50,
    };
    assert_eq!(control.state().activity, activity);
    assert_eq!(ask(&mut control, Request::Cancel), Reply::Accepted);
    assert!(!control.advance(20, 50));
    control.finish(Outcome::Failed(Failure::Cancelled), NOW);
    assert_eq!(control.state().found, Some(FOUND));

    assert_eq!(ask(&mut control, install), Reply::Accepted);
    assert_eq!(control.installed().found, None);
    control.finish(Outcome::Installed(FOUND.version), NOW);
    assert_eq!(control.state().found, None);
}

#[test]
fn a_version_already_present_is_forgotten() {
    for (version, expected) in [
        ([1, 0, 9], Some(FOUND)),
        ([1, 1, 0], None),
        ([2, 0, 0], None),
    ] {
        let mut control = control(Choice::Daily);
        control.searched(Published::New(FOUND), DATE);
        control.forget_until(version);
        assert_eq!(control.state().found, expected);
    }
    let mut control = control(Choice::Daily);
    control.searched(Published::New(FOUND), DATE);
    let saved = control.searched(Published::Unusable([1, 1, 0]), DATE);
    assert_eq!(saved.found, None);
}
