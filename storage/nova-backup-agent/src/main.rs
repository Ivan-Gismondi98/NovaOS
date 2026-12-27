//! Programma delle copie di sicurezza automatiche, che la sessione avvia in secondo piano.
//!
//! Riceve la cartella personale in sola lettura, i dischi esterni e i segreti delle copie. Finché l'utente non ha
//! scelto un disco non fa nulla. Un disco senza il suo archivio non viene mai modificato.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    program::run();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::collections::BTreeMap;
    use std::os::nova::take_service;
    use std::path::Path;
    use std::time::Duration;

    use nova_backup::Key;
    use nova_backup_agent::disks::{Result, now, random, read_key, volumes, with_volume};
    use nova_backup_agent::{
        COMPLETED, FAILED, Failures, INTERVAL, back_up, has_archive, time_left,
    };
    use nova_external_disks::{ExternalDisks, Id};
    use nova_rt::ipc::{Channel, Handle, wait};
    use nova_secrets_client::Secrets;
    use nova_system_sounds_client::SystemSounds;

    const HOME: &str = "/dati";
    /// Attesa prima di riprovare dopo un errore, per esempio se un altro programma sta leggendo il disco.
    const RETRY: Duration = Duration::from_secs(5 * 60);
    /// Attesa più lunga: l'utente può scegliere un disco in qualsiasi momento.
    const LONGEST: Duration = Duration::from_secs(60 * 60);

    /// Un suono in ritardo non serve più.
    const SOUND_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

    struct Agent {
        disks: ExternalDisks,
        secrets: Secrets,
        /// Volumi collegati, con il numero del collegamento e l'istante del prossimo controllo. Un disco tolto e
        /// ricollegato, anche mentre se ne esamina un altro, ha un numero diverso.
        known: BTreeMap<Id, (u32, Duration)>,
        key: Option<Key>,
        sounds: Option<SystemSounds>,
        failures: Failures<Id>,
    }

    fn service(name: &str) -> Option<Channel> {
        take_service(name).and_then(Handle::from_raw).map(Channel)
    }

    pub(crate) fn run() {
        let disks = service(nova_external_disks::SERVICE).map(ExternalDisks);
        let secrets = service(nova_secrets_client::SERVICE).map(Secrets);
        let (Some(disks), Some(secrets)) = (disks, secrets) else {
            return;
        };
        let mut agent = Agent {
            disks,
            secrets,
            known: BTreeMap::new(),
            key: None,
            sounds: service(nova_system_sounds_client::SERVICE).map(SystemSounds),
            failures: Failures::default(),
        };
        // Senza il gestore dei dischi esterni non resta nulla da fare: la prossima sessione ne trova un altro.
        if let Err(error) = agent.work() {
            println!("Copie automatiche interrotte: {error}");
        }
    }

    impl Agent {
        fn work(&mut self) -> Result {
            let event = self.disks.watch().map_err(|error| format!("{error:?}"))?;
            loop {
                let next = self.check()?;
                let left = next.map_or(LONGEST, |next| next.saturating_sub(nova_rt::now()));
                // Scaduto il tempo si controlla di nuovo, come dopo un avviso.
                let _ = wait(&[&event.0], Some(left.min(LONGEST)));
            }
        }

        /// Controlla i dischi appena collegati e quelli per cui è il momento. Restituisce l'istante del prossimo
        /// controllo.
        fn check(&mut self) -> Result<Option<Duration>> {
            let volumes = volumes(&self.disks)?;
            self.known.retain(|id, (connection, _)| {
                let mut volumes = volumes.iter();
                volumes.any(|volume| volume.id == *id && volume.connection == *connection)
            });
            let key = match read_key(&self.secrets) {
                Ok(key) => key,
                Err(error) => {
                    println!("Copie automatiche rinviate: {error}");
                    return Ok(Some(nova_rt::now() + RETRY));
                }
            };
            if key != self.key {
                self.known.clear();
                self.failures = Failures::default();
                self.key = key;
            }
            let Some(key) = self.key.clone() else {
                return Ok(None);
            };
            for volume in volumes {
                let due = self.known.get(&volume.id);
                if due.is_some_and(|(_, due)| *due > nova_rt::now()) {
                    continue;
                }
                let left = self.back_up(&volume.id, &key).unwrap_or_else(|error| {
                    println!("Copia di sicurezza rinviata: {error}");
                    RETRY
                });
                let due = nova_rt::now() + left;
                self.known.insert(volume.id, (volume.connection, due));
            }
            Ok(self.known.values().map(|(_, due)| *due).min())
        }

        /// Copia su un disco, se contiene l'archivio e se è il momento. Restituisce il tempo fino al prossimo
        /// controllo.
        fn back_up(&mut self, id: &Id, key: &Key) -> Result<Duration> {
            // Un disco occupato da altri non è una copia fallita.
            let mut has_failed = false;
            let left = with_volume(&self.disks, id, false, |disk| {
                let left = time_left(disk, key, now()?);
                has_failed = left.is_err() && has_archive(disk);
                Ok(left?)
            });
            if has_failed {
                self.report_failure(id);
            }
            let left = left?;
            match left {
                None => return Ok(INTERVAL),
                Some(Duration::ZERO) => {}
                Some(left) => {
                    println!("Copia di sicurezza già presente");
                    return Ok(left);
                }
            }
            let done = with_volume(&self.disks, id, true, |disk| {
                let done = back_up(disk, Path::new(HOME), key, now()?, &mut random);
                has_failed = done.is_err();
                Ok(done?)
            });
            if has_failed {
                self.report_failure(id);
            }
            let done = done?;
            println!(
                "Copia di sicurezza eseguita: {} file, {} non letti, {} copie scadute eliminate",
                done.totals.files, done.totals.skipped, done.expired
            );
            self.failures.clear(id);
            self.play(COMPLETED);
            Ok(INTERVAL)
        }

        fn report_failure(&mut self, id: &Id) {
            if self.failures.record(*id) {
                self.play(FAILED);
            }
        }

        fn play(&self, event: &str) {
            if let Some(sounds) = &self.sounds {
                match sounds.play(event, SOUND_TIMEOUT) {
                    Ok(outcome) => println!("Suono {event}: {outcome:?}"),
                    Err(error) => println!("Suono {event} non accettato: {error:?}"),
                }
            }
        }
    }
}
