//! Audio di un'applicazione.

use std::os::nova::take_service;
use std::time::Duration;

use nova_audio_client::{Audio, Error, PERIOD, Refusal, WHOLE};
use nova_rt::ipc::{Channel, Handle};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(20));
/// Periodi riprodotti o registrati: un decimo di secondo.
const COUNT: usize = 20;

/// Può sempre riprodurre, ma registrare solo con il permesso. Non controlla mai l'audio degli altri.
pub(crate) fn check(has_microphone: bool) {
    let handle = take_service(nova_audio_client::SERVICE).and_then(Handle::from_raw);
    let audio = Audio(Channel(handle.expect("canale dell'audio assente")));
    let mut playback = audio.play().unwrap();
    for _ in 0..COUNT {
        playback.write(&[[1000, -1000]; PERIOD], TIMEOUT).unwrap();
    }
    playback.drain(TIMEOUT).unwrap();
    let denied = |error| assert_eq!(error, Some(Error::Refused(Refusal::Denied)));
    denied(audio.status(WHOLE).err());

    if !has_microphone {
        denied(audio.record().err());
        return;
    }
    let mut recording = audio.record().unwrap();
    for _ in 0..COUNT {
        // Il suono registrato è un contatore: lo scrive tools/nova-dev, `sound.rs`.
        let period = recording.read(TIMEOUT).unwrap();
        let values = period.map(|[low, high]| i32::from(high) << 15 | i32::from(low));
        assert!(
            values.windows(2).all(|pair| pair[1] == pair[0] + 1),
            "suono registrato errato"
        );
    }
    println!("Microfono usato da un'applicazione con il permesso");
}
