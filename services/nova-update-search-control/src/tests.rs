use super::*;

const LONGEST: State = State {
    choice: Choice::Daily,
    is_configured: true,
    activity: Activity::Installing { done: 3, total: 9 },
    outcome: Some(Outcome::Installed([1, 2, 3])),
    last_search: Some(1_800_000_000),
    found: Some(Found {
        version: [4, 5, u32::MAX],
        length: 9,
    }),
    revision: 7,
};

#[test]
fn requests_survive_the_trip() {
    for request in [
        Request::GetState,
        Request::Share,
        Request::SetDaily(true),
        Request::SetDaily(false),
        Request::Search,
        Request::Install([7; 16]),
        Request::Cancel,
    ] {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = request.encode(&mut data);
        assert_eq!(Request::decode(kind, &data[..length]), Some(request));
        assert_eq!(Request::decode(kind, &data[..=length]), None);
    }
    assert_eq!(Request::decode(3, &[2]), None);
    assert_eq!(Request::decode(5, &[0; 15]), None);
    assert_eq!(Request::decode(7, &[]), None);
}

#[test]
fn replies_survive_the_trip() {
    let state = |outcome, choice, activity| {
        Reply::State(State {
            outcome,
            choice,
            activity,
            ..State::default()
        })
    };
    let mut replies = vec![
        Reply::Shared,
        Reply::Accepted,
        Reply::Busy,
        Reply::Refused,
        Reply::State(LONGEST),
        state(None, Choice::Unasked, Activity::Idle),
        state(Some(Outcome::Latest), Choice::Off, Activity::Searching),
        state(Some(Outcome::Found), Choice::Daily, Activity::Idle),
        state(
            Some(Outcome::Unusable([1, 0, 2])),
            Choice::Daily,
            Activity::Idle,
        ),
    ];
    replies.extend(Failure::ALL.map(|failure| {
        state(
            Some(Outcome::Failed(failure)),
            Choice::Unasked,
            Activity::Idle,
        )
    }));
    for reply in replies {
        let mut data = [0; MAX_LENGTH];
        let (kind, length) = reply.encode(&mut data);
        assert_eq!(Reply::decode(kind, &data[..length]), Some(reply));
        for shorter in 0..length {
            assert_eq!(Reply::decode(kind, &data[..shorter]), None);
        }
    }
}

#[test]
fn unknown_values_are_refused() {
    let mut data = [0; MAX_LENGTH];
    let (kind, length) = Reply::State(State::default()).encode(&mut data);
    // Dopo i quattro byte della revisione, ogni byte sceglie tra pochi valori.
    for index in 4..length {
        let mut data = data;
        data[index] = 9;
        assert_eq!(Reply::decode(kind, &data[..length]), None, "{index}");
    }
}
