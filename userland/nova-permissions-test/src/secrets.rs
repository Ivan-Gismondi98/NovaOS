//! Segreti della sessione e dell'applicazione.

use std::hint::black_box;
use std::os::nova::take_service;
use std::time::Duration;

use nova_permissions_client::{Application, Profile};
use nova_rt::ipc::{Channel, Handle};
use nova_secrets_client::{Error, Refusal, Request, SERVICE, Secrets, State};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));

/// Testo che Linux cercherà nel disco: non deve trovarlo né nei file né in questo programma, quindi si
/// compone durante l'esecuzione.
fn text(first: u8) -> Vec<u8> {
    let first = black_box(first);
    (0..24)
        .map(|index| b'a' + (first + index * 7) % 26)
        .collect()
}

pub(crate) fn connect() -> Secrets {
    let handle = take_service(SERVICE).and_then(Handle::from_raw);
    Secrets(Channel(handle.expect("servizio dei segreti assente")))
}

fn put(secrets: &Secrets, name: &str, value: &[u8]) {
    let request = Request::Put { name, value };
    secrets.perform(&request, TIMEOUT).unwrap();
}

/// Nella sessione. I segreti salvati dalla prima si devono ritrovare nelle altre.
pub(crate) fn check_session(secrets: &Secrets, is_first: bool) {
    if is_first {
        // Prima dell'avvio c'era già un file alterato.
        assert_eq!(secrets.state(TIMEOUT), Ok(State::Unreadable));
        assert_eq!(get(secrets, "posta"), Err(Error::Refused(Refusal::Locked)));
        secrets.perform(&Request::Erase, TIMEOUT).unwrap();
        assert_eq!(
            get(secrets, "posta"),
            Err(Error::Refused(Refusal::NotFound))
        );
        put(secrets, "posta", &text(0));
    }
    assert_eq!(get(secrets, "posta"), Ok(text(0)));
    assert_eq!(secrets.state(TIMEOUT), Ok(State::Open));
    let names = [0, 1].map(|index| secrets.name(index, TIMEOUT));
    let expected = [Ok("posta".into()), Err(Error::Refused(Refusal::NotFound))];
    assert_eq!(names, expected);
    // Solo il servizio di identità apre i segreti di un utente.
    let error = secrets.perform(&Request::Delete(1000), TIMEOUT);
    assert_eq!(error, Err(Error::Refused(Refusal::Denied)));
}

/// Nell'applicazione, che ha già salvato il proprio segreto se `is_first` è falso.
pub(crate) fn check_application(is_first: bool) {
    let secrets = connect();
    assert_eq!(secrets.state(TIMEOUT), Ok(State::Open));
    let missing = Err(Error::Refused(Refusal::NotFound));
    assert_eq!(get(&secrets, "posta"), missing);
    let own = get(&secrets, "accesso");
    if is_first {
        assert_eq!(own, missing);
        put(&secrets, "accesso", &text(3));
    } else {
        assert_eq!(own, Ok(text(3)));
    }
    let other = Application {
        name: "editor",
        profile: Profile::Standard,
    };
    for request in [Request::ShareApplication(other), Request::Erase] {
        let error = secrets.perform(&request, TIMEOUT);
        assert_eq!(error, Err(Error::Refused(Refusal::Denied)));
    }
}

fn get(secrets: &Secrets, name: &str) -> Result<Vec<u8>, Error> {
    secrets.get(name, TIMEOUT).map(|value| value.to_vec())
}
