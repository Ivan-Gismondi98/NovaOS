# Suoni di sistema

I 40 suoni ufficiali di NOVA OS e le regole con cui saranno riprodotti. I requisiti sono nella REV18, le scelte nelle decisioni [0059](../decisions/0059-suoni-di-sistema.md), [0140](../decisions/0140-pagina-dei-suoni.md), [0141](../decisions/0141-suoni-della-scrivania.md) e [0142](../decisions/0142-volumi-dei-suoni.md).

**Hanno un suono i 33 eventi che il sistema conosce già; gli altri 7, della batteria, dell'alimentatore e del Bluetooth, aspettano le funzioni a cui appartengono.** Ogni utente sceglie i propri nella pagina Suoni delle [Impostazioni](../apps/impostazioni.md#suoni).

![Pagina Suoni delle Impostazioni: volume, silenzio, profili ed eventi in NOVA Pure, e testo al 150% in NOVA Deep Blue](../design/prototipo/nova-os-suoni.jpg)

*Schermate reali in QEMU, affiancate.*

| Percorso | Contenuto |
|---|---|
| `assets/audio/` | I suoni: WAV a 48 kHz, stereo, 16 bit, lo stesso formato del [servizio audio](servizio-audio.md) |
| `assets/audio/catalogo.txt` | Identificatore, file, profilo e correzione del volume di ogni evento |
| `assets/audio/SHA256SUMS` | Impronte dei file |
| `docs/audio/suoni/` | Documenti ricevuti con i suoni, invariati |
| `audio/nova-system-sounds` | Catalogo, preferenze, lettura dei WAV, limiti alla riproduzione e messaggi |
| `audio/nova-sound-manager` | NOVA Sound Manager, il servizio `suoni` |
| `audio/nova-system-sounds-client` | Accesso dei programmi |

## Catalogo

```text
rete.persa = system/network/NOVA_Network_Lost.wav standard -4
```

Dopo il file c'è il profilo più ridotto che attiva il suono, poi la correzione del volume in decibel. Pareggia i file, che hanno volumi molto diversi: i livelli sono nella [decisione 0142](../decisions/0142-volumi-dei-suoni.md).

| Profilo | Suoni attivi |
|---|---|
| Silenzioso | Nessuno |
| Minimal | 6, `minimal` |
| Standard, predefinito | 17, `minimal` e `standard` |
| Completo | Tutti i 40 |

## Uso

Un programma segnala un evento con `play` e il suo identificatore, per esempio `rete.persa`. Il servizio risponde appena il suono inizia:

| Risposta | Significato |
|---|---|
| `Played` | Il suono è iniziato |
| `Disabled` | Le preferenze lo escludono, oppure il volume generale è a zero o in silenzio |
| `Limited` | Troppi suoni, o lo stesso, in poco tempo |
| `Unavailable` | Manca l'audio, oppure il file non si può leggere |

Un evento che non è nel catalogo viene rifiutato. Il canale arriva come servizio `suoni` e dà un solo ruolo:

| Chi | Può |
|---|---|
| Sistema, servizi e componenti della sessione | Segnalare ogni evento |
| Sessione dell'utente | Segnalare ogni evento, leggere e cambiare le preferenze, provare un suono |
| RustyFiles | Segnalare i due eventi del Cestino e i suoni generici delle applicazioni |
| Impostazioni | Leggere e cambiare le preferenze dell'utente, provare un suono |
| Applicazione con il permesso `notifiche` | Chiedere `notifiche.ordinaria`, `completata`, `fallita` e `conferma` |
| Applicazione senza il permesso | Nulla: non riceve il canale |

Senza scheda audio il servizio funziona e risponde `Unavailable`. Se il servizio audio riparte, il suono in corso si perde e il successivo usa quello nuovo.

## Eventi del sistema

Li segnala il programma iniziale, `services/nova-system`. Quelli delle copie arrivano da `storage/nova-backup-agent`.

| Evento | Quando |
|---|---|
| `alimentazione.avvio` | Il sistema è partito |
| `aggiornamenti.completato` | Una nuova versione del sistema ha superato la prova: prende il posto del suono di avvio |
| `aggiornamenti.fallito` | Una nuova versione non è riuscita ad avviarsi ed è tornata in uso la precedente: anche questo prende il posto del suono di avvio, una volta sola |
| `alimentazione.spegnimento` | Il sistema sta per chiudersi, dopo aver salvato il registro delle operazioni |
| `sessione.accesso`, `sessione.uscita` | Un utente entra o esce |
| `sessione.blocco`, `sessione.sblocco` | L'utente [blocca lo schermo](../decisions/0134-accesso-e-blocco.md), o lo sblocca con la password |
| `sessione.sospensione`, `sessione.risveglio` | Il computer si sospende, o si risveglia. Il primo prende il posto di `sessione.blocco`. Nei 10 secondi dopo il risveglio i suoni del cavo di rete tacciono, perché la scheda riparte. Si sentono solo con il profilo Completo |
| `rete.persa`, `rete.ripristinata` | Il cavo di rete viene scollegato o ricollegato |
| `dispositivi.usb-collegato`, `dispositivi.usb-rimosso` | Un disco USB viene collegato o tolto. Quelli già presenti all'avvio non suonano |
| `dispositivi.non-riconosciuto` | Un disco USB appena collegato non contiene partizioni che il sistema sa riconoscere |
| `file.backup-completato` | Una [copia automatica](../storage/copie-di-sicurezza.md#copie-automatiche) è riuscita. Si sente solo con il profilo Completo |
| `file.backup-fallito` | Una copia automatica non è riuscita. I tentativi successivi tacciono finché una copia riesce |
| `notifiche.errore` | Un servizio si interrompe e non riparte più, o viene escluso, oppure il sistema riparte dopo un errore |

Il programma iniziale non attende mai i suoni: un evento che non si riesce a segnalare entro 5 secondi si perde. Fanno eccezione lo spegnimento, che attende la fine del saluto, al massimo 11 secondi, e la sospensione, che attende il proprio suono, al massimo 3; se il suono è spento, o il computer è in silenzio, non attendono.

Tempi misurati in QEMU senza KVM, scenario `suoni-spenti`, una prova con i suoni e una senza:

| Passaggio | Con i suoni | Senza |
|---|---|---|
| Dalla chiusura della scrivania al riavvio | 5,5 s | 0,3 s |
| Dal kernel alla scrivania, due avvii | 7,5 e 8,4 s | 5,0 e 5,7 s |

Lo spegnimento e il riavvio guadagnano la durata del saluto su qualunque computer. All'avvio nessuno attende il suono: la differenza è il lavoro per leggerlo e riprodurlo mentre il sistema parte, e su un computer vero va ancora misurata. L'installazione di un aggiornamento non attende suoni; il riavvio che la conclude segue la tabella.

### Eventi della scrivania e dei file

| Evento | Quando | Origine |
|---|---|---|
| `interfaccia.finestra-aperta`, `interfaccia.finestra-chiusa` | Si apre o si chiude una finestra. Quelle ritrovate dopo un guasto del servizio grafico tacciono | Scrivania |
| `interfaccia.finestra-massimizzata` | Una finestra viene ingrandita, non quando torna com'era | Scrivania |
| `interfaccia.finestra-minimizzata` | Una finestra viene ridotta a icona | Scrivania |
| `interfaccia.schermata` | [RustyShot](../apps/rustyshot.md) legge lo schermo | Scrivania |
| `interfaccia.menu-aperto` | Si apre un menu o un pannello della scrivania | Scrivania |
| `interfaccia.volume` | Il volume scelto nei Controlli rapidi è in uso. Trascinando il cursore conta l'ultimo valore | Scrivania |
| `notifiche.ordinaria` | Compare l'avviso di una notifica. Tace con Non disturbare, con l'elenco aperto o se l'applicazione è silenziata | Scrivania |
| `notifiche.avviso` | Compare l'avviso di un'applicazione interrotta | Scrivania |
| `aggiornamenti.disponibile` | La [ricerca giornaliera](../apps/impostazioni.md#dalla-rete) trova una nuova versione, una volta sola per versione. Si sente solo con il profilo Completo | Scrivania |
| `notifiche.conferma` | Si chiede se eliminare per sempre, preparare un disco, chiudere durante una copia, o uscire con applicazioni ancora aperte | RustyFiles e scrivania |
| `notifiche.completata` | Una copia o uno spostamento è finito. Se l'utente lo interrompe tace | RustyFiles |
| `notifiche.fallita` | Un'operazione sui file non è riuscita, anche in parte | RustyFiles |
| `file.nel-cestino`, `file.cestino-svuotato` | Uno o più elementi vanno nel Cestino, o il Cestino resta vuoto dopo un'eliminazione definitiva | RustyFiles |

Quelli dell'interfaccia, `notifiche.conferma`, `notifiche.completata`, `notifiche.fallita` e `file.cestino-svuotato` sono spenti finché l'utente non sceglie Completo o non li accende. La scrivania e RustyFiles non attendono la risposta: se il servizio non risponde a 4 richieste, le successive si perdono.

Lo stato del cavo arriva dal servizio di rete, a cui si può chiedere un canale che riceve ogni cambiamento.

## Preferenze

Ogni utente ha un profilo, un volume e un silenzio generale. Accendere o spegnere un singolo evento crea il profilo Personalizzato a partire da quello in uso, sostituendo il precedente. Scegliere un altro profilo non lo cancella.

```text
nova-suoni 1
profilo personalizzato
volume 80
muto no
base standard
spento file.nel-cestino
```

Il servizio le conserva in `preferenze-suoni/<utente>.txt`, che nessun altro programma vede. Una scelta vale solo dopo essere stata salvata. Un file errato viene rifiutato per intero e messo da parte come `<utente>.alterato`; l'utente riparte da Standard.

Per gli eventi del sistema valgono le preferenze di chi è entrato. Quando nessuno è entrato, quindi anche all'avvio, valgono quelle dell'ultimo utente: chi sceglie Silenzioso non sente nemmeno il suono di avvio. Un ospite può cambiarle, ma si perdono all'uscita.

Il volume riguarda solo i suoni di sistema e cambia anche quelli in corso. Si aggiunge al volume generale e alla correzione del catalogo.

L'anteprima, `preview`, fa sentire un suono anche se è spento, ma non con il silenzio generale.

### Suoni dell'utente

Con `replace` l'utente usa un proprio file al posto di quello originale, che resta al suo posto. Il suo volume non viene corretto. Il file deve avere lo stesso formato; il servizio lo controlla prima di copiarlo in `preferenze-suoni/<utente>/<evento>.wav`. `Restore` torna all'originale per un evento, `Reset` per tutti insieme alle altre preferenze: in entrambi i casi la copia viene eliminata. Se la copia manca o è danneggiata si sente l'originale. Un ospite non può sostituire suoni.

Nelle Impostazioni il file si sceglie con la [finestra di sistema](../decisions/0205-finestra-per-scegliere-un-file.md): la pagina ne riceve una copia e non vede i documenti.

## Limiti alla riproduzione

- Lo stesso evento non si ripete per 500 ms, né mentre il suo suono è in corso.
- In 2 secondi iniziano al massimo 4 suoni. I 6 di Minimal non hanno questo limite.
- Le applicazioni, tutte insieme, possono iniziare un suono ogni 2 secondi, sempre meno importante di quelli del sistema.
- Si sentono al massimo 2 suoni insieme. Uno più importante prende il posto del meno importante; gli altri si perdono, senza coda.

Quando un limite esclude un suono del sistema, il registro dice quale: `Repeated` per una ripetizione, `Burst` per una raffica, `Busy` se i posti sono occupati. Per le applicazioni non lo scrive, perché potrebbero riempirlo.

## Aggiungere o sostituire un suono

1. Copiare il file in `assets/audio/`, nel formato indicato e lungo al massimo 10 secondi.
2. Aggiornare `catalogo.txt`. L'identificatore di un evento esistente non cambia. Se il volume è diverso dal livello previsto, la prova `sounds_are_as_loud_as_decided` indica di quanti decibel.
3. Rigenerare le impronte dalla cartella `assets/audio`:

   ```bash
   find . -name '*.wav' -printf '%P\n' | LC_ALL=C sort | xargs sha256sum > SHA256SUMS
   ```

4. Eseguire `cargo nova check`. Un test confronta ancora il catalogo con quello originale: se l'insieme dei suoni cambia, va aggiornato anche il test.

## Prove

Su Linux: catalogo valido ed errato, file mancanti o in più, impronte, formato, volume percepito dopo la correzione, stato iniziale uguale al catalogo originale e suoni dell'interfaccia attivi solo in Completo. Per le regole: profili e modifiche, preferenze salvate e rilette, testi errati, WAV danneggiati, incompleti o in altri formati, 200.000 file alterati a caso, ripetizioni e raffiche.

In QEMU, nel sistema completo:

- scenario `permessi`: un suono esce per intero, uguale al suo file con la sola correzione del volume, campione per campione; lo stesso evento non si ripete finché non è finito, poi sì; un suono spento non parte, ma si può provare; eventi inesistenti e nomi errati vengono rifiutati; un suono dell'utente esce per intero al volume scelto, mentre un file in un altro formato viene rifiutato; le preferenze si ritrovano nelle sessioni successive; un'applicazione ottiene solo i suoni generici; il canale delle Impostazioni cambia le preferenze ma non segnala eventi; il suono di avvio esce per intero e quello di spegnimento arriva fino in fondo; scollegare e ricollegare il cavo di rete, entrare e uscire hanno il proprio suono;
- scenario `identita`, senza scheda audio: il servizio parte e risponde; un utente non trova le scelte di un altro; un file di preferenze errato non impedisce l'accesso; un ospite non può sostituire suoni;
- scenario `suoni-guasto`: il servizio audio si interrompe durante un suono; quel suono si perde, quelli dopo il riavvio escono per intero;
- scenario `scelta-file`: un file scelto dai documenti sostituisce un suono ed esce per intero; uno che di un suono ha solo il nome viene rifiutato;
- scenario `impostazioni-suoni`: tre utenti scelgono i suoni dalla pagina delle Impostazioni; ciò che ascoltano esce per intero al volume scelto, e in silenzio non esce nulla, nemmeno allo spegnimento;
- scenario `suoni-scrivania`: finestre, menu, volume, copie, conferme, Cestino, notifiche e un'applicazione interrotta producono undici suoni, interi e nell'ordine giusto;
- scenario `suoni-spenti`: con i suoni di avvio e spegnimento spenti il computer si riavvia senza attese; con il computer in silenzio si spegne senza attese; dalla scheda audio non esce nulla;
- scenario `accesso`, senza scheda audio: bloccare e sbloccare lo schermo chiedono il proprio suono.

I suoni sono stati ascoltati su un computer vero, con NOVA OS in una macchina virtuale. Non ancora provato: NOVA OS avviato direttamente sul computer.

## Limiti attuali

- Se il servizio `suoni` riparte durante una sessione, questa perde il proprio canale: fino al prossimo accesso la pagina Suoni non è disponibile. Valgono quelle salvate dall'ultimo utente.
- Un proprio suono deve avere già il formato giusto: gli altri file vengono rifiutati, non convertiti.
- Eliminare un utente non elimina le sue preferenze. Il numero di un utente non viene riutilizzato, quindi nessun altro le riceve.

## Tappe

| Tappa | Contenuto | Stato |
|---|---|---|
| S1 | File, catalogo e controlli | Realizzata |
| S2 | Regole: profili, preferenze, lettura dei file, limiti alle ripetizioni | Realizzata |
| S3 | Servizio e interfaccia per i programmi | Realizzata |
| S4 | Preferenze salvate, anteprima, suoni sostitutivi, applicazioni | Realizzata |
| S5 | I 7 eventi già presenti nel sistema, poi aggiornamenti, dischi USB e copie di sicurezza | Realizzata |
| S6 | Pagina nelle Impostazioni | Realizzata; manca la scelta di un proprio file |
| Dopo S6 | Finestre, menu, volume, avvisi, copie, conferme e Cestino | Realizzata |
