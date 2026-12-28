//! Programma delle copie di sicurezza automatiche, che la sessione avvia in secondo piano.
//!
//! Riceve la cartella personale in sola lettura, i dischi esterni e i segreti delle copie. Finché l'utente non ha
//! scelto un disco non fa nulla. Un disco senza il suo archivio si modifica solo se l'utente lo sceglie per le copie.
//!
//! Il thread principale lavora sui dischi. Un altro risponde alle Impostazioni, che non devono attendere una copia.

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
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::thread;
    use std::time::Duration;

    use nova_backup::{Key, Restored};
    use nova_backup_agent::control::{Control, Job};
    use nova_backup_agent::disks::{
        RESTORE, Result, adopt, all_volumes, choose, failure, now, random, read_key, with_volume,
    };
    use nova_backup_agent::{
        COMPLETED, Done, FAILED, Failures, INTERVAL, back_up, has_archive, list, look, restore,
        restore_item, time_left,
    };
    use nova_backup_control::{Activity, Content, Disk, MAX_LENGTH, Outcome, PROTOCOL, Request};
    use nova_external_disks::{ExternalDisks, Id, Volume};
    use nova_rt::ipc::{Channel, Event, Handle, Message, wait};
    use nova_secrets_client::Secrets;
    use nova_system_sounds_client::SystemSounds;

    const HOME: &str = "/dati";
    /// Attesa prima di riprovare dopo un errore, per esempio se un altro programma sta leggendo il disco.
    const RETRY: Duration = Duration::from_secs(5 * 60);
    /// Attesa più lunga: l'utente può scegliere un disco in qualsiasi momento.
    const LONGEST: Duration = Duration::from_secs(60 * 60);
    const SECTOR: u64 = 512;

    /// Un suono in ritardo non serve più.
    const SOUND_TIMEOUT: Option<Duration> = Some(Duration::from_secs(5));

    /// Ciò che i due thread condividono.
    struct Shared {
        control: Mutex<Control>,
        /// C'è qualcosa da fare.
        wake: Event,
    }

    impl Shared {
        fn lock(&self) -> MutexGuard<'_, Control> {
            self.control.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    struct Agent {
        disks: ExternalDisks,
        secrets: Secrets,
        /// Volumi collegati, con il numero del collegamento e l'istante del prossimo controllo. Un disco tolto e
        /// ricollegato, anche mentre se ne esamina un altro, ha un numero diverso.
        known: BTreeMap<Id, (u32, Duration)>,
        key: Option<Key>,
        sounds: Option<SystemSounds>,
        failures: Failures<Id>,
        shared: Arc<Shared>,
    }

    fn service(name: &str) -> Option<Channel> {
        take_service(name).and_then(Handle::from_raw).map(Channel)
    }

    pub(crate) fn run() {
        let disks = service(nova_external_disks::SERVICE).map(ExternalDisks);
        let secrets = service(nova_secrets_client::SERVICE).map(Secrets);
        let (Some(disks), Some(secrets), Ok(wake)) = (disks, secrets, Event::new()) else {
            return;
        };
        let shared = Arc::new(Shared {
            control: Mutex::default(),
            wake,
        });
        if let Some(channel) = service(nova_backup_control::SERVICE) {
            let shared = shared.clone();
            thread::spawn(move || serve(&channel, &shared));
        }
        let mut agent = Agent {
            disks,
            secrets,
            known: BTreeMap::new(),
            key: None,
            sounds: service(nova_system_sounds_client::SERVICE).map(SystemSounds),
            failures: Failures::default(),
            shared,
        };
        // Senza il gestore dei dischi esterni non resta nulla da fare: la prossima sessione ne trova un altro.
        if let Err(error) = agent.work() {
            println!("Copie automatiche interrotte: {error}");
        }
    }

    /// Risponde alle Impostazioni finché la sessione è aperta.
    fn serve(channel: &Channel, shared: &Shared) {
        loop {
            let mut data = [0; MAX_LENGTH];
            let Ok(received) = channel.receive(&mut data, None) else {
                return;
            };
            let request = Request::decode(received.kind, &data[..received.length]);
            let Some(request) = request.filter(|_| received.protocol == PROTOCOL) else {
                return;
            };
            let (reply, is_waking) = shared.lock().answer(&request);
            if is_waking {
                // Al peggio la richiesta attende il controllo successivo.
                let _ = shared.wake.signal();
            }
            let mut data = [0; MAX_LENGTH];
            let Some((kind, length)) = reply.encode(&mut data) else {
                return;
            };
            let mut message = Message {
                protocol: PROTOCOL,
                kind,
                data: &data[..length],
                ..Message::default()
            };
            if channel.send(&mut message, None).is_err() {
                return;
            }
        }
    }

    impl Agent {
        fn work(&mut self) -> Result {
            let event = self.disks.watch().map_err(|error| format!("{error:?}"))?;
            loop {
                let job = self.shared.lock().take_job();
                if let Some(job) = job {
                    self.perform(job);
                }
                let next = self.check()?;
                let left = next.map_or(LONGEST, |next| next.saturating_sub(nova_rt::now()));
                // Scaduto il tempo si controlla di nuovo, come dopo un avviso.
                let _ = wait(&[&event.0, &self.shared.wake.0], Some(left.min(LONGEST)));
            }
        }

        /// Controlla i dischi appena collegati e quelli per cui è il momento. Restituisce l'istante del prossimo
        /// controllo.
        fn check(&mut self) -> Result<Option<Duration>> {
            let (volumes, unsuitable) = all_volumes(&self.disks)?;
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
            let is_watched = {
                let mut control = self.shared.lock();
                control.set_archive(self.key.is_some());
                control.is_watched()
            };
            if self.key.is_none() && !is_watched {
                return Ok(None);
            }
            self.list(&volumes, unsuitable);
            for volume in volumes {
                let due = self.known.get(&volume.id);
                if due.is_some_and(|(_, due)| *due > nova_rt::now()) {
                    continue;
                }
                let left = self.examine(&volume.id).unwrap_or_else(|error| {
                    println!("Copia di sicurezza rinviata: {error}");
                    RETRY
                });
                let due = nova_rt::now() + left;
                self.known.insert(volume.id, (volume.connection, due));
            }
            Ok(self.known.values().map(|(_, due)| *due).min())
        }

        /// Aggiorna l'elenco dei dischi per l'utente. Il nome si legge dal disco, quindi una volta sola.
        fn list(&self, volumes: &[Volume], unsuitable: usize) {
            let old = self.shared.lock().disks().to_vec();
            let disks = volumes.iter().map(|volume| {
                let is_known = self.known.contains_key(&volume.id);
                let mut old = old.iter();
                let old = old.find(|disk| is_known && disk.id == volume.id);
                old.cloned().unwrap_or_else(|| Disk {
                    id: volume.id,
                    name: self.disks.name(&volume.id).map_or_else(
                        |_| String::new(),
                        |name| nova_backup_control::shorten(name.as_str()).into(),
                    ),
                    bytes: volume.sectors * SECTOR,
                    content: Content::Unknown,
                })
            });
            let disks = disks.collect();
            let unsuitable = unsuitable.try_into().unwrap_or(u8::MAX);
            self.shared.lock().set_disks(disks, unsuitable);
        }

        /// Guarda che cosa contiene un disco, e se è il momento fa una copia. Restituisce il tempo fino al prossimo
        /// controllo.
        fn examine(&mut self, id: &Id) -> Result<Duration> {
            let Some(left) = self.look(id)? else {
                return Ok(INTERVAL);
            };
            if !left.is_zero() {
                println!("Copia di sicurezza già presente");
                return Ok(left);
            }
            self.shared.lock().begin(Activity::Copying);
            let done = self.back_up(id);
            self.finish(&done, copied);
            done?;
            Ok(INTERVAL)
        }

        /// Tempo che manca alla prossima copia, se il disco contiene quelle dell'utente.
        fn look(&mut self, id: &Id) -> Result<Option<Duration>> {
            // Un disco occupato da altri non è una copia fallita.
            let mut has_failed = false;
            let found = with_volume(&self.disks, id, false, |disk| {
                let found = look(disk, self.key.as_ref());
                has_failed = found.is_err() && has_archive(disk);
                Ok(found?)
            });
            if has_failed {
                self.report_failure(id);
            }
            let (content, copies) = found?;
            let left = match content {
                Content::Own => Some(time_left(&copies, now()?)),
                _ => None,
            };
            self.shared.lock().set_content(id, content, copies);
            Ok(left)
        }

        fn back_up(&mut self, id: &Id) -> Result<Done> {
            let key = self.key.clone().ok_or("nessuna chiave")?;
            let mut has_failed = false;
            let mut found = None;
            let done = with_volume(&self.disks, id, true, |disk| {
                let done = back_up(disk, Path::new(HOME), &key, now()?, &mut random);
                has_failed = done.is_err();
                // Dopo un errore restano quelle di prima.
                found = look(disk, Some(&key)).ok();
                Ok(done?)
            });
            if let Some((content, copies)) = found {
                self.shared.lock().set_content(id, content, copies);
            }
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
            Ok(done)
        }

        fn finish<T>(&self, result: &Result<T>, describe: impl Fn(&T) -> Outcome) {
            let outcome = match result {
                Ok(done) => describe(done),
                Err(error) => {
                    println!("Operazione sulle copie non riuscita: {error}");
                    Outcome::Failed(failure(&**error))
                }
            };
            self.shared.lock().finish(outcome);
        }

        /// Esegue ciò che ha chiesto l'utente.
        fn perform(&mut self, job: Job) {
            self.shared.lock().begin(job.activity());
            match job {
                Job::Create(id) => {
                    let recovery = choose(&self.disks, &id, &self.secrets);
                    let result = recovery.map(|recovery| self.shared.lock().show(recovery));
                    self.known.remove(&id);
                    self.finish(&result, |()| Outcome::Ready);
                }
                Job::Adopt(id, recovery) => {
                    let result = adopt(&self.disks, &id, &recovery, &self.secrets);
                    self.known.remove(&id);
                    self.finish(&result, |()| Outcome::Ready);
                }
                Job::BackUp => {
                    let result = self.own_disk().and_then(|id| {
                        let done = self.back_up(&id)?;
                        // La prossima è tra un giorno.
                        if let Some((_, due)) = self.known.get_mut(&id) {
                            *due = nova_rt::now() + INTERVAL;
                        }
                        Ok(done)
                    });
                    self.finish(&result, copied);
                }
                Job::Restore(copy, folder) => {
                    let result = self.read_archive(|disk, key| {
                        restore(disk, key, copy, Path::new(RESTORE), &folder)
                    });
                    self.finish(&result, restored);
                }
                Job::RestoreItem(copy, folder, path) => {
                    let result = self.read_archive(|disk, key| {
                        restore_item(disk, key, copy, Path::new(RESTORE), &folder, &path)
                    });
                    self.finish(&result, restored);
                }
                Job::Browse(copy) => {
                    let result = self.read_archive(|disk, key| list(disk, key, copy));
                    let result =
                        result.map(|listing| self.shared.lock().set_listing(copy, listing));
                    self.finish(&result, |()| Outcome::Listed);
                }
            }
        }

        /// Usa le copie dell'utente senza modificarle.
        fn read_archive<T>(
            &self,
            operation: impl FnOnce(&Path, &Key) -> std::result::Result<T, nova_backup::Error>,
        ) -> Result<T> {
            let id = self.own_disk()?;
            let key = self.key.as_ref().ok_or("nessuna chiave")?;
            with_volume(&self.disks, &id, false, |disk| Ok(operation(disk, key)?))
        }

        fn own_disk(&self) -> Result<Id> {
            let control = self.shared.lock();
            let mut disks = control.disks().iter();
            let own = disks.find(|disk| disk.content == Content::Own);
            Ok(own.ok_or("il disco delle copie non è collegato")?.id)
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

    fn count(number: u64) -> u32 {
        number.try_into().unwrap_or(u32::MAX)
    }

    fn restored(restored: &Restored) -> Outcome {
        Outcome::Restored {
            files: count(restored.files),
            damaged: count(restored.damaged.len() as u64),
        }
    }

    fn copied(done: &Done) -> Outcome {
        Outcome::Copied {
            skipped: count(done.totals.skipped),
        }
    }
}
