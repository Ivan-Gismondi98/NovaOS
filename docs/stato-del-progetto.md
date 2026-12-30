# Stato del progetto

A che punto è NOVA OS, che cosa resta da fare e come riprendere il lavoro da un computer vuoto. Fotografia del **30 dicembre 2026, ore 23:20**; i numeri aggiornati sono sempre nel [README](../README.md#avanzamento), l'elenco completo in [avanzamento](avanzamento.md).

## In breve

- **37,6% fatto.** Su 359 voci, 8 sono complete, 283 funzionano solo in QEMU e valgono metà, 68 sono da fare.
- **Mai provato su un computer fisico.** È il limite più importante: senza quella prova l'avanzamento non può superare circa il 44%.
- **Nessuna versione pubblicata.** Mancano licenza e chiave definitiva.

| Fase | Contenuto | Fatto |
|---|---|---:|
| 0 | Fondazioni e ambiente di sviluppo | 83% |
| 1 | Primo avvio in QEMU | 50% |
| 2 | Protocollo di avvio | 40% |
| 3 | Memoria | 43% |
| 4 | Processori, interrupt e timer | 37% |
| 5 | Thread, processi e scheduler | 50% |
| 6 | Comunicazione e servizi isolati | 50% |
| 7 | Driver e dispositivi virtuali | 42% |
| 8 | Archiviazione e filesystem | 46% |
| 9 | Servizi di base, identità e sicurezza | 43% |
| 10 | Rete | 36% |
| 11 | Audio | 42% |
| 12 | Schermo, finestre e input | 35% |
| 13 | Desktop e applicazioni | 46% |
| 14 | Pacchetti e aggiornamenti | 39% |
| 14B | Compatibilità con Linux | 37% |
| 15 | Installazione, riparazione e copie | 43% |
| 16 | Browser e password | 38% |
| 17 | AI facoltativa | 5% |
| 18 | ARM64 | 22% |
| 19 | Qualità, sicurezza e distribuzione | 31% |

Il 50% di una fase vuol dire che tutto funziona in QEMU e niente è ancora stato provato su un computer vero.

## Che cosa funziona

Ogni punto è verificato da uno scenario in QEMU, salvo dove indicato.

| Area | Oggi |
|---|---|
| Sistema | Kernel, processi isolati, driver e servizi separati che ripartono da soli, più processori |
| Desktop | Barra, dock, launcher, notifiche, tre temi, ricerca, più schermi, gesti, lettore dello schermo in italiano |
| Applicazioni | RustyFiles, RustyDisks, RustyMonitor, RustySecurity, RustyVault, RustyPhotos, RustyShot, RustyTerminal, RustyStore, Impostazioni |
| Browser | NOVA Browser: schede, preferiti, cronologia cifrata, scaricamenti, cookie, audio e video nei formati liberi, WebAssembly. Provato anche con siti veri, in una macchina virtuale con virtualizzazione |
| Programmi per Linux | VSCodium, Claude Code, ArtCraft e Brave, in un recinto |
| Rete | Cavo, VPN WireGuard, firewall, nomi cifrati. Il Wi-Fi funziona con una scheda simulata |
| Dischi | ext4, exFAT, NTFS, riparazione, copie di sicurezza, formato cifrato LUKS2 |
| Installazione | Su disco con UEFI, chiavetta avviabile, aggiornamenti con ritorno alla versione precedente |
| AI | Un modello locale risponde a una domanda, senza rete. Spenta finché non la si accende |
| ARM64 | Processori, memoria, programmi isolati, interrupt e driver dei dispositivi |

## Lavoro non ancora in `main`

| Dove | Contenuto | Punto |
|---|---|---|
| `claude/disco-cifrato-avvio` | Installazione con i dati cifrati e frase all'accensione | Finita e provata in QEMU; si riallinea a `main`, poi si unisce |
| `claude/consigli-regole-fisse` | Consigli su risorse e sicurezza, senza modello | Scritta; prove in QEMU in corso |
| `claude/project-thread-5surkn` | Browser: nome del sito nascosto all'inizio delle connessioni | Provato su Linux; mancano la prova in QEMU e i documenti |
| `claude/project-thread-vy2cal` | AI: meno memoria, permessi per misure, documenti e domande ricordate | Prova in QEMU in corso |
| `claude/arm64-tappe-4-6` | ARM64: sistema completo, isolamento dei dispositivi, programmi per Linux | Scritte; si riallineano a `main` una alla volta |

Gli altri rami `claude/…` contengono lavoro già unito o prove superate.

## Difetti e limiti aperti

- **Brave:** ciò che si scrive può comparire con molto ritardo. A computer tranquillo bastano 15-55 millisecondi; mentre un altro programma scrive molto sul disco le prime lettere arrivano dopo 2-3 secondi. Il sospetto, non ancora dimostrato, è che Brave attenda il servizio dei file, che serve una richiesta alla volta. JavaScript senza compilazione veloce non sembra la causa. Inoltre: prima apertura lenta di un sito pesante, circa 10 secondi; niente notifiche dei siti; non si aggiorna da solo.
- **NOVA Browser, film:** in finestra da 6 a 24 immagini al secondo nei primi 80 secondi, con attese fino a 0,4 secondi. Senza finestra 30 stabili. La correzione della memoria (#379) va ancora provata con la finestra. Durante un film la memoria di QEMU cresce di circa 25 MB al minuto.
- **NOVA Browser, ricerca:** di rado, circa una prova su cinque in emulazione, una ricerca scritta subito dopo «Torna indietro» da un sito non raggiunto non parte. Causa non trovata.
- **NOVA Browser, funzioni assenti:** WebGL e IndexedDB, che mancano in Servo.
- **Memoria frammentata** dopo molto uso: lo sfondo a 4K chiede 32 MB tutti di seguito e può non trovarli.
- **AI locale:** il modello di prova sbaglia spesso, 3 risposte del tutto giuste su 8 in italiano.
- **Cifratura** di dischi, archivi e password, e WPA3: mai esaminate da un esperto indipendente.
- **ARM64:** niente SATA, Wi-Fi e schermo del firmware; non funzionano i programmi che compilano codice mentre girano, come un browser.
- **Prove lente:** con più QEMU insieme, `scrivania`, `impostazioni`, `inattivita`, `voce-riserva` e `suoni-scrivania` possono fallire per lentezza. Da sole riescono.

## Che cosa resta, per punti

I punti sono quelli che una voce aggiunge al totale quando funziona in QEMU. Provarla su un computer vero ne aggiunge altrettanti.

### Si può fare subito, senza hardware

| Voce | Fase | Punti |
|---|---|---:|
| Contesto dell'AI e permessi, assistente, automazioni, consigli, strumenti per sviluppatori, AI nel cloud | 17 | 0,46 ciascuna |
| ARM64: sistema completo, isolamento dei dispositivi, programmi per Linux, sospensione | 18 | 0,31 ciascuna |
| Un motore per ogni sito, Web Shield, siti veri provati, password di RustyVault nel browser | 16 | 0,26 ciascuna |
| Cifratura del disco | 8 | 0,13 |
| Installazione senza UEFI | 15 | 0,13 |
| Nome del sito nascosto, Network Performance Engine | 10 | 0,12 ciascuna |
| Servizi per sviluppatori | 14 | 0,11 |
| Tastiere sui controller USB più vecchi (UHCI) | 7 | 0,09 |
| Trascinamento con i programmi per Linux; estensioni, Git e debug negli editor; altre app di ArtCraft | 14B | 0,07 ciascuna |
| Suoni di sospensione e risveglio, parte dei 9 eventi mancanti | 11 | 0,07 per tutti e 9 |
| Testi cinesi, giapponesi e coreani, e la loro scrittura | 13 | 0,06 ciascuna |

### Serve un computer fisico

- **Prova su un primo computer:** 0,76 punti, la voce singola che vale di più. Poi le 283 voci provate solo in QEMU, che insieme valgono circa 34 punti.
- Schede grafiche con accelerazione, touchpad, Bluetooth, batteria, Thunderbolt, schede di rete, Wi-Fi e audio vere.
- Misure di prestazioni ed energia, elenco dei modelli compatibili.

### Aspetta una decisione del responsabile

| Decisione | Che cosa sblocca |
|---|---|
| Licenza e canale per le vulnerabilità (A-01, A-05) | Contributi esterni e distribuzione |
| Chiave definitiva e chi la custodisce | Versioni firmate, Secure Boot, prima pubblicazione |
| Diritti sui formati exFAT e NTFS (Q-04) | Distribuzione |
| Tappe P1-P9 della REV19 (T-05) | Memoria compressa, swap, Adaptive Performance Engine |
| Edizioni (E-01, E-04, E-06) | NOVA OS Light, Pro e AI Integrated |
| Modello linguistico definitivo e da dove scaricarlo | AI installabile da RustyStore |
| JavaScript veloce in Brave, uso del marchio e scelte della [decisione 0338](decisions/0338-brave.md) | Pubblicazione del pacchetto di Brave |
| Comodità dei video in NOVA Browser, terza tappa di audio e video | Lavoro sui video |
| NOVA Boot Manager al posto di Limine | Limine resta quello predefinito fino ad allora |
| Revisione esterna di sicurezza | Togliere «sperimentale» dalla cifratura |

Molte scelte tecniche sono state fatte per delega e aspettano di essere riviste: sono «da rivedere» nel [registro delle decisioni](decisions/README.md).

## Prova sul primo computer fisico

È tutto pronto per provare NOVA OS da una chiavetta su un vecchio portatile, **senza toccare il suo disco**. Mancano la chiavetta e il giorno.

1. Procurarsi una chiavetta da almeno 8 GB, meglio 32.
2. Ricreare l'ambiente di sviluppo, come sotto, e il file: `cargo nova usb --output chiavetta.img`.
3. Copiarlo sulla chiavetta con un programma per immagini di dischi. **La copia cancella tutto ciò che la chiavetta contiene.**
4. Collegare il portatile alla rete con il cavo, disattivare Secure Boot e scegliere la chiavetta all'accensione.
5. Eseguire «Prove di questo computer» e fotografare l'esito, poi usare il desktop.

La guida completa è in [Avvio da una chiavetta](boot/avvio-da-chiavetta.md). L'installazione sul disco è un passo separato e vuole un'altra approvazione.

## Ricreare l'ambiente da zero

Tutto ciò che serve è nel repository, tranne il motore del browser e i modelli, che si ricreano.

1. **Windows:** installare WSL2 e Ubuntu 24.04 seguendo la [guida](development/ambiente-windows-wsl.md). Serve un amministratore di Windows solo se WSL manca. Lasciare liberi almeno 60 GB: una cartella di compilazione completa ne occupa circa 20.
2. **Repository**, nella cartella personale di Ubuntu:

   ```sh
   git clone https://github.com/Ivan-Gismondi98/NovaOS.git
   cd NovaOS
   ```

3. **Strumenti**, con la password di Ubuntu:

   ```sh
   scripts/setup-ubuntu.sh
   scripts/check-prereqs.sh
   ```

4. **Controlli**, in un terminale nuovo:

   ```sh
   cargo nova check
   cargo nova run
   ```

5. **Usare NOVA OS** in una finestra. `--kvm` vuole l'[accelerazione](development/ambiente-windows-wsl.md#accelerazione-kvm-facoltativa):

   ```sh
   cargo nova desktop --kvm
   ```

6. **NOVA Browser**, facoltativo: `cargo nova engine --test` compila il motore in circa un'ora e chiede [altri strumenti](browser/motore.md#preparare-il-pacchetto).
7. **Brave**, facoltativo: `cargo nova craft brave` ([come](apps/brave.md)).

Il disco virtuale di prova riparte vuoto: utenti e documenti creati dentro NOVA OS non fanno parte del repository.

## Riprendere il lavoro

- Le regole sono in [`CLAUDE.md`](../CLAUDE.md) e [`CONTRIBUTING.md`](../CONTRIBUTING.md); la specifica vincolante è la REV20, nella radice.
- Prima si finiscono i rami della tabella «Lavoro non ancora in `main`», poi si segue l'ordine per punti.
- Prima di ogni pull request: `cargo nova check`, gli scenari dei componenti modificati, README e `cargo nova progress`.
