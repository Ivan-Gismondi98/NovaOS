# NOVA OS

<p align="center">
  <img src="docs/design/references/nova-logo-reference.png" alt="Logo di riferimento di NOVA OS: una N a nastro, azzurra e viola, con orbita e stella" width="420">
</p>

NOVA OS è il progetto di un sistema operativo desktop originale, scritto principalmente in Rust, con kernel ibrido e modulare. Le architetture previste sono x86-64, da cui si parte, e ARM64.

## Stato attuale

**Sono concluse la Fase 0, fondazioni e ambiente di sviluppo, la Fase 1, primo avvio UEFI in QEMU, la Fase 2, protocollo di avvio e HAL, la Fase 3, memoria, la Fase 4, interrupt, timer e processori, la Fase 5, thread, processi e scheduler, la Fase 6, comunicazione e servizi isolati, la Fase 7, driver e dispositivi virtuali, la Fase 8, archiviazione, filesystem e libreria standard, la Fase 9, servizi di base, identità e sicurezza, la Fase 10, rete, la Fase 11, audio, la Fase 12, schermo, finestre e input, la Fase 14, pacchetti, e la Fase 14B, compatibilità con Linux.** Della Fase 12 restano scritti [i limiti](docs/display/verifica-fase-12.md#che-cosa-resta-fuori). La Fase 13, desktop, è iniziata dai [componenti delle applicazioni](docs/design/componenti.md). Non esiste ancora un sistema operativo utilizzabile.

| Area | Stato |
|---|---|
| Specifica (REV19) | Redatta; diverse decisioni sono ancora aperte |
| Ambiente di sviluppo | Guida Windows/WSL2, script e toolchain fissata |
| Controlli automatici | Formattazione, clippy, test e scenari in locale; CI solo a mano |
| QEMU | Il firmware OVMF avvia, tramite Limine, un kernel minimo |
| Kernel | Gestisce eccezioni, memoria, interrupt, timer e più processori; esegue thread e programmi isolati, anche con più thread, che si scambiano messaggi. Dopo l'avvio affida tutto al [programma iniziale](docs/services/avvio-del-sistema.md) |
| Grafica | Logo, tre temi e icone approvati. Un [servizio isolato](docs/display/finestre.md) mostra finestre vere su uno o più schermi virtuali, con mouse, tastiera e tocco |
| Driver | Driver isolati, scelti e riavviati da un gestore; per ora solo generatore di numeri casuali, disco, scheda di rete, scheda audio, scheda grafica, tastiera, mouse e schermo tattile virtuali. [Tastiere, mouse e tavolette USB](docs/drivers/usb.md) simulati da QEMU funzionano con le finestre e si possono collegare e togliere a sistema acceso. Le applicazioni riproducono suoni e, con il permesso, usano rete e microfono. Nessun hardware fisico |
| File | Servizio isolato su partizioni ext4, con permessi per cartella |
| Programmi | La libreria standard di Rust funziona con file, thread, processi e rete. Primo programma di terze parti: `hexyl`. All'avvio ne parte uno solo, letto dal disco |
| Applicazioni | [Pacchetti firmati](docs/apps/pacchetti.md), installati e avviati con i soli permessi concessi, anche per programmi di Linux |
| Desktop | [Componenti](docs/design/componenti.md) delle applicazioni pronti; dock, barra e Impostazioni non iniziati (Fase 13) |

Una funzione viene indicata come implementata solo quando esistono codice reale, test pertinenti e una verifica documentata.

## Direzione visiva

NOVA OS avrà un solo Design System e tre temi selezionabili. Le immagini sono **riferimenti di progetto, non schermate del sistema**: l'interfaccia non è ancora implementata e i dati mostrati sono dimostrativi.

**NOVA Pure**: chiaro, luminoso, essenziale.

![Riferimento visivo del tema NOVA Pure](docs/design/references/nova-ui-pure.png)

**NOVA Cosmic**: blu notte, viola e ciano, con dock laterale.

![Riferimento visivo del tema NOVA Cosmic](docs/design/references/nova-ui-cosmic.png)

**NOVA Deep Blue**: blu profondo con accenti ciano.

![Riferimento visivo del tema NOVA Deep Blue](docs/design/references/nova-ui-deep-blue.png)

Misure, temi, marchio e piano di lavoro sono nella [documentazione grafica](docs/design/README.md). I [mockup statici](docs/design/mockups/README.md) mostrano i tre temi ricostruiti accanto ai riferimenti.

## Obiettivi

- Un desktop moderno e accessibile, con identità visiva propria.
- Sicurezza strutturale: processi isolati, privilegi minimi, permessi revocabili.
- Funzioni essenziali disponibili senza account, cloud, AI o connessione.
- Telemetria disattivata per impostazione predefinita.
- Aggiornamenti atomici con possibilità di tornare indietro.
- Applicazioni native e compatibilità progressiva con quelle Linux.

## Come si procede

Lo sviluppo avanza per fasi piccole e verificabili. I primi test si svolgono solo in macchine virtuali: NOVA OS non va installato sul computer principale.

Per iniziare, seguire la [guida per Windows e WSL2](docs/development/ambiente-windows-wsl.md). Poi, dal terminale di Ubuntu:

```sh
cargo nova check   # formattazione, clippy e test
cargo nova run     # avvia in QEMU il kernel minimo
```

## Documenti

| Documento | Contenuto |
|---|---|
| [Specifica REV19](NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV19.md) | Riferimento vincolante del progetto |
| [Ambiente Windows/WSL2](docs/development/ambiente-windows-wsl.md) | Preparazione del computer di sviluppo |
| [Build e test](docs/development/build-e-test.md) | Comandi disponibili |
| [Protocollo di avvio](docs/boot/protocollo-di-avvio.md) | Dati consegnati dal loader al kernel |
| [Versioni del sistema](docs/boot/versioni-del-sistema.md) | Due versioni sul disco, avvio di prova e ritorno alla precedente |
| [Installazione](docs/boot/installazione.md) | Piano delle partizioni, anteprima, conferma e scrittura del sistema |
| [Riparazione](docs/boot/riparazione.md) | Diagnosi e recupero di un disco che non si avvia |
| [Supporto di installazione](docs/boot/supporto.md) | Ambiente avviabile da cui installare e riparare NOVA OS |
| [HAL ed eccezioni](docs/kernel/hal.md) | Codice legato al processore e gestione degli errori |
| [Memoria del kernel](docs/kernel/memoria.md) | Allocatori, tabelle di pagina e heap |
| [Interrupt e tempo](docs/kernel/interrupt-e-tempo.md) | Interrupt, orologio, timer e lavoro rinviato |
| [Spegnimento e riavvio](docs/kernel/alimentazione.md) | Registri del firmware con cui si spegne il computer |
| [Processori](docs/kernel/processori.md) | Avvio e coordinamento dei processori |
| [Thread](docs/kernel/thread.md) | Thread del kernel, attese e scheduler |
| [Processi](docs/kernel/processi.md) | Programmi isolati, invarianti di sicurezza e chiamate |
| [Esecuzione speculativa](docs/kernel/esecuzione-speculativa.md) | Difese da Meltdown, Spectre e attacchi simili |
| [Handle e messaggi](docs/kernel/messaggi.md) | Diritti, revoca, eventi e canali tra programmi |
| [Dispositivi](docs/kernel/dispositivi.md) | Riconoscimento PCI e uso dei dispositivi da parte dei driver |
| [Gestore dei dispositivi](docs/drivers/gestore-dei-dispositivi.md) | Dichiarazione, avvio, controllo e riavvio dei driver |
| [Dischi](docs/drivers/dischi.md) | Protocollo dei dischi e driver del disco virtuale |
| [Schede di rete](docs/drivers/schede-di-rete.md) | Scambio di pacchetti e driver della scheda virtuale |
| [Schede audio](docs/drivers/schede-audio.md) | Riproduzione, registrazione e driver della scheda virtuale |
| [Tastiere, mouse e schermi tattili](docs/drivers/input.md) | Eventi, istanti e driver dei dispositivi virtuali |
| [USB](docs/drivers/usb.md) | Tastiere, mouse e tavolette USB, collegati anche a sistema acceso |
| [Schermi](docs/drivers/schermi.md) | Immagini, puntatore e driver della scheda grafica virtuale |
| [Servizio audio](docs/audio/servizio-audio.md) | Suoni di più programmi, volumi e microfono |
| [Suoni di sistema](docs/audio/suoni-di-sistema.md) | I 40 suoni ufficiali; profilo, volume e suoni sostitutivi di ogni utente; nessun evento ancora collegato |
| [Finestre](docs/display/finestre.md) | Protocollo dei programmi, regole delle finestre e dell'input |
| [Componenti](docs/design/componenti.md) | Pulsanti, menu, campi ed elenchi delle applicazioni; dati per il lettore schermo |
| [Protocolli di rete](docs/network/protocolli.md) | TCP/IP: funzioni, regole e limiti |
| [Servizio di rete](docs/network/servizio-di-rete.md) | Connessioni dei programmi, isolamento e riavvio |
| [Filesystem](docs/storage/filesystem.md) | ext4, regole di salvataggio e prove di spegnimento |
| [Copie di sicurezza](docs/storage/copie-di-sicurezza.md) | Archivio cifrato, chiavi e ripristino |
| [Volumi](docs/storage/volumi.md) | Partizioni dei dischi, stati e servizi che le usano |
| [Servizio dei file](docs/storage/servizio-dei-file.md) | Permessi per cartella, uso ed errori |
| [Avvio del sistema](docs/services/avvio-del-sistema.md) | Programma iniziale, ordine dei componenti e interruzioni |
| [Gestore dei servizi](docs/services/gestore-dei-servizi.md) | Avvio, collegamento e riavvio dei servizi |
| [Registro delle operazioni](docs/services/registro-delle-operazioni.md) | Operazioni importanti per la sicurezza, conservate sul computer |
| [Diagnostica locale](docs/services/diagnostica.md) | Resoconto su dispositivi, driver e servizi, senza dati personali |
| [Identità](docs/services/identita.md) | Utenti, password, sessioni e cartelle personali |
| [Permessi](docs/services/permessi.md) | Profili, scelte degli utenti e applicazioni isolate |
| [Pacchetti](docs/apps/pacchetti.md) | Applicazioni firmate: formato, installazione e strumenti |
| [Gestore delle applicazioni](docs/apps/gestore-delle-applicazioni.md) | Avvio, controllo della firma e fine delle applicazioni |
| [Archivi](docs/apps/archivi.md) | Pacchetti e aggiornamenti scaricati dalla rete |
| [Segreti](docs/services/segreti.md) | Credenziali cifrate con la password dell'utente |
| [Libreria standard](docs/development/libreria-standard.md) | Programmi Rust ordinari: funzioni disponibili e mancanti |
| [Programmi per Linux](docs/compat/programmi-linux.md) | Funzionamento, chiamate tradotte e limiti |
| [Registro degli strumenti](docs/development/strumenti.md) | Versioni, fonti e licenze degli strumenti |
| [CLAUDE.md](CLAUDE.md) | Istruzioni per lo sviluppo con Claude Code |
| [Registro delle decisioni](docs/decisions/README.md) | Decisioni approvate, proposte e punti aperti |
| [Progettazione grafica](docs/design/README.md) | Design System, temi, marchio e piano dell'interfaccia |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Branch, commit e revisione |
| [SECURITY.md](SECURITY.md) | Regole di sicurezza del repository |
| [Inventario delle licenze](LICENSES/README.md) | Dipendenze e componenti di terze parti |

## Licenza

La licenza di NOVA OS non è ancora stata scelta. Finché non lo sarà, il repository non concede permessi di riutilizzo del codice o dei documenti.
