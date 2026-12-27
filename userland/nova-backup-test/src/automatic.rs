//! Programma avviato come sessione, che prova le copie automatiche su un disco esterno. I dischi e i controlli su Linux
//! sono in `tools/nova-dev`, `backups.rs`: vanno cambiati insieme.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    program::run().unwrap();
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod program {
    use std::fs;
    use std::io::{BufRead, BufReader};
    use std::os::nova::take_service;
    use std::path::Path;
    use std::process::{ChildStdout, Stdio};
    use std::time::Duration;

    use nova_backup::{HEADER, KEEP_FOR};
    use nova_backup_agent::disks::{
        Result, choose, command, now, random, read_key, secrets, volumes, with_volume,
    };
    use nova_backup_agent::{archive_folder, back_up};
    use nova_external_disks::{ExternalDisks, Id, Volume};
    use nova_rt::ipc::{Channel, Event, Handle, wait};
    use nova_secrets_client::Secrets;
    use nova_system_sounds_client::SystemSounds;

    const LETTER: &str = "/dati/documenti/lettera.txt";
    const TIMEOUT: Option<Duration> = Some(Duration::from_secs(60));
    /// Settori del disco delle copie: l'altro è più piccolo.
    const LARGEST: u64 = 30_000;

    fn service(name: &str) -> Channel {
        let handle = take_service(name).and_then(Handle::from_raw);
        Channel(handle.expect("servizio assente"))
    }

    /// Attende che i volumi siano `count`.
    fn wait_for(disks: &ExternalDisks, event: &Event, count: usize) -> Result<Vec<Volume>> {
        loop {
            let volumes = volumes(disks)?;
            if volumes.len() == count {
                return Ok(volumes);
            }
            wait(&[&event.0], TIMEOUT).map_err(|error| format!("{error:?}"))?;
        }
    }

    fn expect(lines: &mut BufReader<ChildStdout>, expected: &str) -> Result {
        let mut line = String::new();
        lines.read_line(&mut line)?;
        assert_eq!(line.trim_end(), expected);
        println!("{expected}");
        Ok(())
    }

    /// Con un archivio danneggiato la copia non riesce, e un suono lo segnala. Alla fine l'archivio è come prima.
    fn check_failure(
        disks: &ExternalDisks,
        disk: &Id,
        session: &Secrets,
        sounds: &SystemSounds,
    ) -> Result {
        let header = with_volume(disks, disk, true, |disk| {
            let path = archive_folder(disk).join(HEADER);
            let header = fs::read(&path)?;
            fs::write(&path, "danneggiato")?;
            Ok(header)
        })?;
        let mut agent = command(disks, session, Some(sounds), None)?
            .stdout(Stdio::piped())
            .spawn()?;
        let mut lines = BufReader::new(agent.stdout.take().ok_or("uscita assente")?);
        expect(&mut lines, "Suono file.backup-fallito: Unavailable")?;
        let mut line = String::new();
        lines.read_line(&mut line)?;
        assert!(line.starts_with("Copia di sicurezza rinviata: "), "{line}");
        agent.kill()?;
        agent.wait()?;
        with_volume(disks, disk, true, |disk| {
            Ok(fs::write(archive_folder(disk).join(HEADER), header)?)
        })
    }

    pub(crate) fn run() -> Result {
        let disks = ExternalDisks(service(nova_external_disks::SERVICE));
        let session = Secrets(service(nova_secrets_client::SERVICE));
        let sounds = SystemSounds(service(nova_system_sounds_client::SERVICE));
        let event = disks.watch().map_err(|error| format!("{error:?}"))?;
        let found = wait_for(&disks, &event, 2)?;
        let chosen = found.iter().find(|volume| volume.sectors > LARGEST);
        let chosen = chosen.ok_or("disco delle copie assente")?.id;

        fs::create_dir_all(Path::new(LETTER).parent().unwrap())?;
        fs::write(LETTER, "vecchia\n")?;
        let secrets = secrets(&session)?;
        let recovery = choose(&disks, &chosen, &secrets)?;
        // Solo in una prova: serve a riaprire le copie su Linux.
        println!("Chiave di recupero {}", *recovery.text());
        let key = read_key(&secrets)?.ok_or("chiave assente")?;
        // Come se fosse passato il tempo oltre il quale una copia scade.
        let old = now()? - KEEP_FOR.as_secs() - 60;
        with_volume(&disks, &chosen, true, |disk| {
            Ok(back_up(disk, Path::new("/dati"), &key, old, &mut random)?)
        })?;

        fs::write(LETTER, "nuova\n")?;
        let mut agent = command(&disks, &session, Some(&sounds), None)?
            .stdout(Stdio::piped())
            .spawn()?;
        let mut lines = BufReader::new(agent.stdout.take().ok_or("uscita assente")?);
        expect(
            &mut lines,
            "Copia di sicurezza eseguita: 1 file, 0 non letti, 1 copie scadute eliminate",
        )?;
        // Con le preferenze iniziali si sentono solo le copie non riuscite.
        expect(&mut lines, "Suono file.backup-completato: Disabled")?;
        println!("Disco delle copie da ricollegare");
        wait_for(&disks, &event, 1)?;
        println!("Disco delle copie tolto");
        wait_for(&disks, &event, 2)?;
        expect(&mut lines, "Copia di sicurezza già presente")?;
        agent.kill()?;
        agent.wait()?;
        check_failure(&disks, &chosen, &session, &sounds)?;
        println!("Copie automatiche provate");
        Ok(())
    }
}
