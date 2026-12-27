//! Suoni di sistema: preferenze di un utente in tre sessioni, e ciò che può chiedere un'applicazione.

use std::os::nova::take_service;
use std::thread;
use std::time::{Duration, Instant};

use nova_audio_client::{Audio, WHOLE};
use nova_rt::ipc::{Channel, Handle};
use nova_system_sounds_client::{
    Error, MAX_LENGTH, Outcome, Preset, Profile, Refusal, Reply, Request, SERVICE, SystemSounds,
    Volume,
};

const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
/// Suono sostituito dall'utente, spento in Standard.
const REPLACED: &str = "rete.ripristinata";
/// Campioni del sostituto: due decimi di secondo.
const FRAMES: u32 = 9600;

fn refused<T>(refusal: Refusal) -> Result<T, Error> {
    Err(Error::Refused(refusal))
}

/// Gli stessi campioni sono in tools/nova-dev, `sound.rs`: vanno cambiati insieme.
fn custom_file() -> Vec<u8> {
    let length = FRAMES * 4;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + length).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    // Campioni interi, due canali.
    file.extend([1, 0, 2, 0]);
    file.extend(48_000u32.to_le_bytes());
    file.extend((48_000u32 * 4).to_le_bytes());
    file.extend([4, 0, 16, 0]);
    file.extend(b"data");
    file.extend(length.to_le_bytes());
    for index in 0..FRAMES {
        let value = (index * 97) as i16 | 1;
        file.extend(value.to_le_bytes());
        file.extend(value.wrapping_neg().to_le_bytes());
    }
    file
}

#[track_caller]
fn check_status(sounds: &SystemSounds, profile: Profile, volume: Volume) {
    let mut buffer = [0; MAX_LENGTH];
    let (reply, _) = sounds.ask(&Request::Status, &mut buffer, TIMEOUT).unwrap();
    assert_eq!(reply, Reply::Status { profile, volume });
}

/// Suoni accesi e suoni sostituiti.
fn list(sounds: &SystemSounds) -> (usize, Vec<String>) {
    let (mut enabled, mut replaced) = (0, Vec::new());
    for index in 0.. {
        let mut buffer = [0; MAX_LENGTH];
        match sounds.ask(&Request::GetSound(index), &mut buffer, TIMEOUT) {
            Ok((
                Reply::Sound {
                    id,
                    is_enabled,
                    is_replaced,
                },
                _,
            )) => {
                enabled += usize::from(is_enabled);
                replaced.extend(is_replaced.then(|| id.to_owned()));
            }
            Err(Error::Refused(Refusal::NotFound)) => {
                assert_eq!(index, 40);
                break;
            }
            other => panic!("risposta inattesa: {other:?}"),
        }
    }
    (enabled, replaced)
}

pub(crate) fn wait_for_silence(audio: &Audio) {
    let end = Instant::now() + Duration::from_secs(60);
    while audio.status(WHOLE).unwrap().is_playing {
        assert!(Instant::now() < end, "suono mai finito");
        thread::sleep(Duration::from_millis(20));
    }
}

/// I suoni `rete.persa` e quello sostituito escono per intero: lo controlla tools/nova-dev, `sound.rs`.
pub(crate) fn check_first(sounds: &SystemSounds, audio: &Audio) {
    let play = |id| sounds.play(id, TIMEOUT);
    let perform = |request: Request<'_>| sounds.perform(&request, TIMEOUT);
    assert_eq!(play("rete.inventata"), refused(Refusal::NotFound));
    assert_eq!(play("../catalogo"), refused(Refusal::Request));
    assert_eq!(
        perform(Request::OpenSession(Some(1000))),
        refused(Refusal::Denied)
    );
    check_status(sounds, Profile::Preset(Preset::Standard), Volume::FULL);
    assert_eq!(list(sounds), (17, Vec::new()));
    // Quello di avvio dura più dell'accesso.
    wait_for_silence(audio);
    // I suoni dell'interfaccia sono spenti finché l'utente non li sceglie, ma si possono provare.
    assert_eq!(play("interfaccia.volume"), Ok(Outcome::Disabled));

    assert_eq!(play("rete.persa"), Ok(Outcome::Played));
    // Lo stesso evento non si ripete finché il suo suono non è finito.
    assert_eq!(play("rete.persa"), Ok(Outcome::Limited));
    wait_for_silence(audio);
    assert_eq!(play("rete.persa"), Ok(Outcome::Played));
    wait_for_silence(audio);
    assert_eq!(
        sounds.preview("interfaccia.volume", TIMEOUT),
        Ok(Outcome::Played)
    );
    wait_for_silence(audio);

    let mut file = custom_file();
    file[22] = 1;
    let replace = |id, file: &[u8]| sounds.replace(id, file, TIMEOUT);
    assert_eq!(replace(REPLACED, &file), refused(Refusal::Wave));
    file[22] = 2;
    assert_eq!(replace("rete.inventata", &file), refused(Refusal::NotFound));
    let length = file.len() as u32;
    let id = REPLACED;
    assert_eq!(
        perform(Request::Replace { id, length }),
        refused(Refusal::Request)
    );
    assert_eq!(list(sounds), (17, Vec::new()));
    replace(REPLACED, &file).unwrap();
    perform(Request::SetEnabled {
        id,
        is_enabled: true,
    })
    .unwrap();
    let volume = Volume::new(50, false).unwrap();
    perform(Request::SetVolume(volume)).unwrap();
    assert_eq!(play(REPLACED), Ok(Outcome::Played));
    wait_for_silence(audio);
    check_changed(sounds);
    println!("Suoni di sistema provati");
}

/// Ciò che resta delle modifiche di [`check_first`].
fn check_changed(sounds: &SystemSounds) {
    check_status(sounds, Profile::Custom, Volume::new(50, false).unwrap());
    assert_eq!(list(sounds), (18, vec![REPLACED.to_owned()]));
}

pub(crate) fn check_second(sounds: &SystemSounds) {
    let perform = |request: Request<'_>| sounds.perform(&request, TIMEOUT).unwrap();
    let preview = || sounds.preview(REPLACED, TIMEOUT).unwrap();
    check_changed(sounds);
    perform(Request::Restore(REPLACED));
    assert_eq!(list(sounds), (18, Vec::new()));

    perform(Request::SetProfile(Profile::Preset(Preset::Silent)));
    assert_eq!(list(sounds).0, 0);
    assert_eq!(preview(), Outcome::Played);
    perform(Request::SetVolume(Volume::new(50, true).unwrap()));
    assert_eq!(preview(), Outcome::Disabled);

    sounds.replace(REPLACED, &custom_file(), TIMEOUT).unwrap();
    perform(Request::Reset);
    check_status(sounds, Profile::Preset(Preset::Standard), Volume::FULL);
    assert_eq!(list(sounds), (17, Vec::new()));
    perform(Request::SetProfile(Profile::Preset(Preset::Complete)));
    check_settings(sounds);
    println!("Preferenze dei suoni ritrovate");
}

/// Chi riceve il canale delle impostazioni cambia le stesse preferenze, ma non segnala eventi e non dà canali ad altri.
fn check_settings(sounds: &SystemSounds) {
    let settings = sounds.share_settings(TIMEOUT).unwrap();
    for request in [
        Request::Play("rete.persa"),
        Request::ShareApplication,
        Request::ShareService,
        Request::ShareSettings,
        Request::ShareFiles,
        Request::OpenSession(Some(1000)),
        Request::CloseSession(1),
    ] {
        assert_eq!(
            settings.perform(&request, TIMEOUT),
            refused(Refusal::Denied)
        );
    }
    let silent = Volume::new(100, true).unwrap();
    settings
        .perform(&Request::SetVolume(silent), TIMEOUT)
        .unwrap();
    check_status(sounds, Profile::Preset(Preset::Complete), silent);
    settings
        .perform(&Request::SetVolume(Volume::FULL), TIMEOUT)
        .unwrap();
    let files = sounds.share_files(TIMEOUT).unwrap();
    for event in ["file.nel-cestino", "notifiche.completata"] {
        assert!(files.play(event, TIMEOUT).is_ok());
    }
    for request in [Request::Play("rete.persa"), Request::ShareService] {
        assert_eq!(files.perform(&request, TIMEOUT), refused(Refusal::Denied));
    }
    // Un servizio non può ottenere più di ciò che ha.
    let service = sounds.share_service(TIMEOUT).unwrap();
    assert_eq!(
        service.perform(&Request::ShareSettings, TIMEOUT),
        refused(Refusal::Denied)
    );
}

pub(crate) fn check_third(sounds: &SystemSounds) {
    check_status(sounds, Profile::Preset(Preset::Complete), Volume::FULL);
    assert_eq!(list(sounds), (40, Vec::new()));
}

/// Un'applicazione può chiedere i suoni generici, ma non imitare un avviso del sistema.
pub(crate) fn check_application(has_notifications: bool) {
    let channel = take_service(SERVICE).and_then(Handle::from_raw);
    assert_eq!(channel.is_some(), has_notifications);
    let Some(channel) = channel else {
        return;
    };
    let sounds = SystemSounds(Channel(channel));
    let play = |id| sounds.play(id, TIMEOUT);
    // Tutte le applicazioni insieme hanno un limite, che un'altra può avere appena raggiunto.
    let outcome = play("notifiche.ordinaria").unwrap();
    assert!(
        matches!(outcome, Outcome::Played | Outcome::Limited),
        "{outcome:?}"
    );
    assert_eq!(play("notifiche.ordinaria"), Ok(Outcome::Limited));
    for id in ["notifiche.avviso", "notifiche.errore", "rete.persa"] {
        assert_eq!(play(id), refused(Refusal::Denied));
    }
    for request in [
        Request::ShareApplication,
        Request::ShareSettings,
        Request::ShareFiles,
        Request::Reset,
        Request::Preview("notifiche.ordinaria"),
        Request::SetVolume(Volume::FULL),
        Request::CloseSession(1),
    ] {
        assert_eq!(sounds.perform(&request, TIMEOUT), refused(Refusal::Denied));
    }
}
