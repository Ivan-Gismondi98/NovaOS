# Stato del progetto

A che punto è NOVA OS, che cosa resta da fare e come riprendere il lavoro da un computer vuoto. Fotografia del **31 dicembre 2026, ore 7:50**; i numeri aggiornati sono sempre nel [README](../README.md#avanzamento), l'elenco completo in [avanzamento](avanzamento.md).

## In breve

- **43,0% fatto.** Su 367 voci, 8 sono complete, 309 funzionano solo in QEMU e valgono metà, 50 sono da fare.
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
| 7 | Driver e dispositivi virtuali | 43% |
| 8 | Archiviazione e filesystem | 47% |
| 9 | Servizi di base, identità e sicurezza | 43% |
| 10 | Rete | 39% |
| 11 | Audio | 43% |
| 12 | Schermo, finestre e input | 35% |
| 13 | Desktop e applicazioni | 47% |
| 14 | Pacchetti e aggiornamenti | 42% |
| 14B | Compatibilità con Linux | 39% |
| 15 | Installazione, riparazione e copie | 44% |
| 16 | Browser e password | 47% |
| 17 | AI facoltativa | 38% |
| 18 | ARM64 | 40% |
| 19 | Qualità, sicurezza e distribuzione | 31% |

Il 50% di una fase vuol dire che tutto funziona in QEMU e niente è ancora stato provato su un computer vero.

## Novità dal 30 al 31 dicembre

Dal pomeriggio del 30 l'avanzamento è salito da 36,0% a 43,0%. Le voci con più peso:

- **AI locale:** un modello isolato risponde senza rete, NOVA Assistant esegue comandi in italiano e riordina una cartella dopo una conferma, le applicazioni possono fargli domande con un permesso. Consigli su risorse e sicurezza con regole fisse.
- **ARM64:** da un kernel che si avvia a un sistema completo, con programmi per Linux, pacchetti, installazione e avvio protetto di prova.
- **NOVA Browser:** cronologia cifrata, video, WebAssembly, Web Shield, un motore e permessi per ogni sito, password di RustyVault, prova con siti veri.
- **Dischi e installazione:** dati cifrati a scelta, con frase all'accensione e chiave di recupero; installazione anche senza UEFI.
- **Rete:** nome del sito nascosto a chi osserva, certificati revocati, connessioni lontane più veloci.
- **Desktop:** testi cinesi, giapponesi e coreani, trascinamento tra applicazioni diverse, profili di sistema.

Difetti trovati e corretti nelle stesse ore: quattro riguardano la nuova attesa del disco nei programmi Linux (#390), che poteva lasciare un buco di zeri in un file grande o mescolare ciò che più thread scrivevano; un quinto i cookie, che cambiavano ordine quando un motore del browser si riapriva.

**Giro completo degli scenari**, su `4dec6541`, quindi prima di #419, #408, #420 e #422: su 303, 301 riusciti e nessuno fallito. Sei erano falliti con più macchine virtuali insieme e sono riusciti da soli. Mancano `brave`, ancora in corso quando questa pagina è stata scritta, e `browser-veri`, che dipende da siti esterni e si esegue a parte.

**Quanto pesa la divisione delle voci.** In quelle ore sette voci sono state divise in parti (#381, #384, #386, #387, #391, #402 e #413). Se fossero ancora intere, e da fare finché ne manca una parte, l'avanzamento sarebbe 42,67% invece di 42,95%. Contando intere anche le voci di #372 e #407 sarebbe 42,57%. Come contarle lo decide il responsabile del progetto.

## Che cosa funziona

Ogni punto è verificato da uno scenario in QEMU, salvo dove indicato.

| Area | Oggi |
|---|---|
| Sistema | Kernel, processi isolati, driver e servizi separati che ripartono da soli, più processori |
| Desktop | Barra, dock, launcher, notifiche, tre temi, ricerca, più schermi, gesti, lettore dello schermo in italiano |
| Applicazioni | RustyFiles, RustyDisks, RustyMonitor, RustySecurity, RustyVault, RustyPhotos, RustyShot, RustyTerminal, RustyStore, Impostazioni |
| Browser | NOVA Browser: schede, preferiti, cronologia cifrata, Web Shield contro tracciatori e nomi ingannevoli, scaricamenti, cookie, audio e video nei formati liberi, WebAssembly, password di RustyVault, un motore per ogni sito. Provato anche con siti veri: quattro pagine semplici in uno scenario, gli altri a mano |
| Programmi per Linux | VSCodium, Claude Code, ArtCraft e Brave, in un recinto |
| Rete | Cavo, VPN WireGuard, firewall, nomi cifrati, certificati revocati riconosciuti. Il Wi-Fi funziona con una scheda simulata |
| Dischi | ext4, exFAT, NTFS, riparazione, copie di sicurezza, dati cifrati a scelta durante l'installazione, con una frase all'accensione che si può cambiare |
| Installazione | Su disco, chiavetta avviabile, aggiornamenti con ritorno alla versione precedente |
| AI | NOVA Assistant apre applicazioni e impostazioni, cerca tra i documenti, propone di riordinare una cartella e passa le domande a un modello locale. Il modello risponde senza rete, e legge solo ciò che l'utente permette. Le applicazioni possono fargli domande, con un permesso. Spenta finché non la si accende. Consigli su risorse e sicurezza con regole fisse, senza modello |
| ARM64 | Sistema completo con desktop e applicazioni, driver, isolamento dei dispositivi, programmi per Linux, pacchetti e kit per più processori, installazione, aggiornamenti e Secure Boot di prova |

## Lavoro non ancora in `main`

Nessuno. Gli altri rami `claude/…` contengono lavoro già unito o prove superate.

## Difetti e limiti aperti

- **Brave:** le lettere comparivano con ritardo quando altri programmi usavano il disco. [Corretto](decisions/0361-attese-del-disco-nei-programmi-linux.md) e misurato in QEMU senza KVM: da 5,2 a 0,4 secondi. Va riprovato su un computer Windows con KVM. Inoltre: prima apertura lenta di un sito pesante, circa 10 secondi. In QEMU senza KVM l'avvio dei suoi processi è passato [da 59 a 41 secondi](decisions/0364-servizio-dei-file-piu-pronto.md), anche questo da riprovare; niente notifiche dei siti; non si aggiorna da solo.
- **NOVA Browser, film:** in finestra da 6 a 24 immagini al secondo nei primi 80 secondi, con attese fino a 0,4 secondi. Senza finestra 30 stabili. La correzione della memoria (#379) va ancora provata con la finestra. Durante un film la memoria di QEMU cresce di circa 25 MB al minuto.
- **NOVA Browser, molti video:** dopo 24 tra video e audio aperti in poco tempo nello stesso motore, i seguenti possono non partire.
- **NOVA Browser, siti più usati:** la prova che si ripete apre solo quattro pagine semplici. A mano, il 29 dicembre, la pagina iniziale di GitHub restava vuota al centro e altri siti avevano difetti minori ([elenco](browser/nova-browser.md#siti-veri)). La voce «siti reali provati» è contata come fatta in QEMU perché chiede solo di provarli: 0,26 punti dipendono da questa lettura, che il responsabile deve confermare.
- **NOVA Browser, funzioni assenti:** WebGL e IndexedDB, che mancano in Servo.
- **Memoria frammentata** dopo molto uso: lo sfondo a 4K chiede 32 MB tutti di seguito e può non trovarli.
- **AI locale:** il modello di prova sbaglia spesso, 3 risposte del tutto giuste su 8 in italiano.
- **Cifratura** di dischi, archivi e password, e WPA3: mai esaminate da un esperto indipendente.
- **ARM64:** niente SATA, Wi-Fi e schermo del firmware; non funzionano i programmi che compilano codice mentre girano, come un browser.
- **NOVA Browser, tasti e clic persi:** `browser-siti` è fallito una volta, da solo, perché alcuni tasti non sono arrivati mentre partiva un motore. In un'altra prova un clic è rimasto senza risposta, e in 33 ripetizioni non è più successo. Le cause non sono note.
- **Programmi Linux con più thread:** due scritture oltre 128 KiB nello stesso punto, da due file aperti diversi, possono mescolarsi; se un thread cambia cartella mentre un altro apre un file con un percorso relativo, può valere la cartella nuova ([decisione 0361](decisions/0361-attese-del-disco-nei-programmi-linux.md)).
- **Due servizi sempre pronti a leggere un elenco di certificati revocati,** ora dalla rete e nomi cifrati, riservano insieme 8,6 MiB in più.
- **NOVA Browser, certificati revocati:** se l'elenco dell'autorità non arriva, il sito si apre lo stesso. Chi controlla la rete può bloccarlo.
- **Prove lente:** con più QEMU insieme, `scrivania`, `impostazioni`, `inattivita`, `voce-riserva` e `suoni-scrivania` possono fallire per lentezza. Da sole riescono.

## Che cosa resta, per punti

I punti sono quelli che una voce aggiunge al totale quando funziona in QEMU. Provarla su un computer vero ne aggiunge altrettanti.

### Si può fare subito, senza hardware

| Voce | Fase | Punti |
|---|---|---:|
| AI nel cloud | 17 | 0,46 |
| ARM64: sospensione | 18 | 0,31 |
| Aggiornamenti nei computer senza UEFI | 15 | 0,13 |
| Network Performance Engine | 10 | 0,12 |
| Debug negli editor; estensioni e Git in RSCode; altre app di ArtCraft | 14B | 0,07 ciascuna |
| Scrittura di cinese, giapponese e coreano | 13 | 0,06 |

### Serve un computer fisico

- **Prova su un primo computer:** 0,76 punti, la voce singola che vale di più. Poi le 309 voci provate solo in QEMU, che insieme valgono circa 39 punti.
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
- Prima si finiscono i rami indicati in «Lavoro non ancora in `main`», se ce ne sono, poi si segue l'ordine per punti.
- Prima di ogni pull request: `cargo nova check`, gli scenari dei componenti modificati, README e `cargo nova progress`.
