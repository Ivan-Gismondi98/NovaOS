# Processi

Un processo è un programma con memoria propria, eseguito senza privilegi. Le scelte e i motivi sono nella [decisione 0009](../decisions/0009-processi-e-chiamate.md).

## Invarianti di sicurezza

Scritti prima del codice, come chiede la specifica (cap. 6.7). Ogni invariante ha almeno una prova che tenta di violarlo. I nomi sono quelli di `userland/nova-test-program/src/behavior.rs`.

| ID | Invariante | Prova |
|---|---|---|
| P-1 | Un processo non legge, scrive o esegue memoria del kernel | `ReadAddress`, `WriteAddress`, `ExecuteAddress` |
| P-2 | Un processo non raggiunge la memoria di un altro | `ReadAddress`, `WriteAddress` con un altro processo attivo |
| P-3 | Nessuna pagina utente è insieme scrivibile ed eseguibile | `WriteCode`, `WriteConstant`, `ExecuteStack`, `ExecuteMapped`; il caricatore rifiuta i programmi che lo chiedono |
| P-4 | Un processo non esegue istruzioni riservate e non usa porte di I/O | `Halt`, `DisableInterrupts`, `ReadPort`, `ReadControlRegister`, `ReadModelRegister`, `RaiseTimer` |
| P-5 | Un errore di un processo termina solo quel processo | Tutte: il kernel prosegue |
| P-6 | Ogni puntatore e ogni lunghezza ricevuti da un processo sono verificati prima dell'uso | `BadArguments` |
| P-7 | Il kernel non legge la memoria utente dagli indirizzi del processo, ma pagina per pagina dopo averne controllato i permessi | Per costruzione; SMAP la protegge da errori |
| P-8 | Un processo non supera il proprio limite di memoria | `MemoryLimit` |
| P-9 | Alla fine di un processo tutta la sua memoria torna al kernel | Scenario `processo` |
| P-10 | Un processo non impedisce agli altri di girare e può essere fermato in ogni momento | `Spin`, `CallForever`, `Wait` nello scenario `processo` |
| P-11 | Nessun dato del kernel o di altri processi resta nei registri o nelle pagine consegnate | `Registers`; `Normal` per le pagine |
| P-12 | Un processo ritrova i propri registri vettoriali e non vede quelli di altri; le istruzioni che usano registri non salvati dal kernel sono disabilitate | `KeepVectors`; `ExtendedRegisters`, `WideRegisters` |
| P-13 | Sui processori esposti a Meltdown, le tabelle di un processo non contengono dati del kernel o di altri | Scenario `difese` |
| P-14 | Un processo che ha rinunciato ai permessi non li riottiene in alcun modo | `Confined` nello scenario `messaggi` |

## Memoria

Ogni processo ha le proprie tabelle di pagina. La metà inferiore appartiene solo al processo. Quella superiore è vietata al programma: contiene il kernel oppure, sui processori esposti a Meltdown, solo ciò che serve a [entrarvi](esecuzione-speculativa.md#tabelle-separate).

| Area | Posizione | Permessi |
|---|---|---|
| Programma | Scelta a ogni avvio | Secondo il segmento: codice, costanti o dati |
| Memoria aggiunta | Scelta a ogni avvio, fino a 16 GiB | Lettura e scrittura |
| Stack, 64 KiB o quanto chiesto da chi avvia, fino a 8 MiB; 256 KiB per i programmi con la libreria standard | Scelta a ogni avvio | Lettura e scrittura; sotto non c'è nulla |

Le tabelle di pagina contano nel limite del processo. Ogni pagina è azzerata prima della consegna.

**Quando si occupa.** Il programma e la memoria aggiunta si occupano subito: chi li ottiene non li perde più. Di uno stack si occupano subito 64 KiB e il resto al primo uso, come per la memoria a [indirizzi scelti](#programmi-di-altri-sistemi). Se le pagine del processo sono finite, quel primo uso lo termina.

**Pagine in comune.** Una [copia](#programmi-di-altri-sistemi) della memoria di un processo usa le stesse pagine fisiche, di sola lettura per entrambi. Il primo che ne modifica una ne riceve una propria e riprende da dove era; l'ultimo rimasto tiene l'originale. Vale anche quando a scrivere è il kernel, per una chiamata. Ogni processo conta queste pagine per intero, quindi separarle non può superare il suo limite. Le scelte sono nella [decisione 0128](../decisions/0128-memoria-al-primo-uso.md).

Quando un processo termina, le pagine inutilizzate tornano subito a chi lo ha avviato. Quelle ancora in uso, da un suo discendente o come memoria condivisa, tornano appena si liberano. I processi di un'applicazione per Linux ne ricevono altre anche se chi li ha avviati è terminato, finché l'applicazione è aperta ed entro il suo limite.

## Limiti

Chi avvia un processo ne sceglie i limiti, che non possono superare i propri.

| Risorsa | Limite | Per chi |
|---|---|---|
| Pagine di memoria | Obbligatorio, sottratto a chi avvia. Con `SHARE_PAGES` non si sottrae: ogni pagina usata conta per entrambi, e un sedicesimo del limite di chi avvia, al massimo 4 MiB, resta soltanto a lui | Processo e discendenti |
| Thread nello stesso momento | Facoltativo, più i 32 di ogni processo, o fino a 128 se chi avvia li concede | Processo e discendenti |
| Tempo di processore | Facoltativo, in millesimi di un processore | Processo e discendenti |
| Urgenza | Uguale a chi avvia, in secondo piano o a riposo. In tempo reale solo se chi avvia ha il permesso | Processo e discendenti |
| Handle e oggetti del kernel | 256 e 256; 1024 e 1024 per chi può avere più di 32 thread | Ogni processo |

Con un limite di thread o di tempo il processo apre un [gruppo](thread.md#gruppi), quindi non ottiene più tempo avviando altri thread o altri programmi. Superato il limite di thread, l'avvio fallisce e nient'altro cambia.

## Programmi

`nova-elf` accetta programmi ELF a 64 bit, collegati staticamente e caricabili a qualsiasi indirizzo. Rifiuta segmenti insieme scrivibili ed eseguibili, sovrapposti o oltre 64 MiB. Devono essere per lo stesso processore del kernel. Lo script del linker è in `userland/nova-rt/x86_64.ld`. I programmi caricati dal loader si leggono dove si trovano: copiarli esauriva lo heap del kernel, che è di 64 MiB.

Un processo può creare un programma dal contenuto di un file, fino a 10 MiB ([decisione 0374](../decisions/0374-programmi-fino-a-10-mib.md)), con `CreateProgram`. Il kernel ne fa una copia e la controlla prima di accettarla. Da lì in poi si avvia come ogni altro: vedere [Gestore dei servizi](../services/gestore-dei-servizi.md).

## Chiamate al kernel

Un programma chiama il kernel con `int 0x80`, su [ARM64](arm64.md#programmi) con `svc #0x80`. **L'interfaccia è provvisoria**: numeri ed errori sono in `kernel/nova-abi`, i programmi usano le funzioni di `userland/nova-rt`.

| Chiamata | Effetto |
|---|---|
| `Exit` | Termina il processo con un codice |
| `Log` | Scrive nel registro del kernel fino a 256 byte di testo, senza caratteri di controllo |
| `CreateThread`, `ExitThread`, `WaitAddress`, `WakeAddress`, `SetThreadPointer` | Vedere [Thread](#thread) |
| `Yield`, `Sleep`, `Now`, `Date` | Cede il processore, attende, legge il tempo dall'avvio e la data |
| `CorrectDate` | Corregge la [data](../services/orologio.md) per tutti i programmi, a chi ha l'handle dell'intero computer con il diritto di scrittura |
| `SetProfile` | Cambia il [profilo di sistema](thread.md#profili-di-sistema), a chi ha lo stesso diritto |
| `SetFocus` | Indica l'applicazione che l'utente sta usando, favorita dal profilo `Gaming`, a chi ha l'handle dell'intero computer con il diritto `FOCUS`: il [servizio grafico](../display/finestre.md) |
| `Suspend` | [Sospende il computer](alimentazione.md#sospensione), o dice se si può, a chi ha il diritto di scrittura sull'intero computer |
| `Random` | Fornisce [numeri casuali](#numeri-casuali) dove il processore non ne ha |
| `Map`, `Unmap` | Aggiunge e restituisce memoria |
| `GetUsage` | Dice tempo di processore e memoria di un processo e dei suoi discendenti, oppure di tutto il computer, a chi ne ha l'handle con il diritto di lettura. Senza handle risponde per il programma che chiama. Il motivo è nella decisione [0154](../decisions/0154-rustymonitor.md) |
| `WatchMemory` | Segnala un evento quando la memoria del processo e dei suoi discendenti esce da un intervallo, una volta sola. Serve ad accorgersi in tempo che sta finendo, senza chiederlo di continuo ([decisione 0288](../decisions/0288-avviso-di-memoria-quasi-piena.md)) |
| Le altre | Handle, eventi, canali e flussi: vedere [Handle e messaggi](messaggi.md). Avvio di programmi: vedere [Gestore dei servizi](../services/gestore-dei-servizi.md). Uso dei dispositivi: vedere [Dispositivi](dispositivi.md) |

## Thread

Un programma parte con un thread e può averne fino a 32, che condividono memoria e handle. Chi lo avvia può concedergliene fino a 128 (`CommandExt::many_threads`): ogni [motore di NOVA Browser](../browser/motore.md) ne riceve 96. I programmi Linux che dichiarano quanta memoria usano ne dividono 384 tra i propri processi, vedere la [decisione 0330](../decisions/0330-programmi-con-molti-thread.md), e così NOVA Browser tra i suoi motori. I processi che dividono le pagine con chi li avvia (`SHARE_PAGES`) possono averne quanti lui. Le scelte e i motivi sono nella [decisione 0020](../decisions/0020-thread-dei-programmi.md).

- **Lo stack lo crea il kernel**, anche più grande della memoria del processo, che conta solo la parte usata. Sotto resta una pagina assente e nessuno può toglierlo prima della fine del thread.
- **La fine si attende** con l'handle restituito all'avvio.
- **Le attese tra thread** usano un valore in memoria: `WaitAddress` attende solo se contiene ancora quanto previsto, `WakeAddress` risveglia chi attende quell'indirizzo, tutti o al massimo il numero indicato. Così un cambiamento appena prima dell'attesa non va perso.
- **I dati propri di un thread** si raggiungono con il registro `fs`, che il kernel ripristina a ogni ripresa.
- `Exit` e ogni errore terminano tutto il processo. `ExitThread` termina solo il thread; con l'ultimo finisce il processo.

## Numeri casuali

I programmi li chiedono al processore, con `nova_rt::random`. I processori precedenti al 2012 circa non ne hanno: allora li fornisce il kernel, con `kernel/nova-entropy`. Alla prima richiesta misura migliaia di volte la durata di una stessa operazione, che varia sempre di qualche ciclo, e ne ricava un seme da cui ottiene tutti gli altri numeri. Se le misure sono troppo regolari la richiesta fallisce. Le scelte e i motivi sono nella [decisione 0292](../decisions/0292-numeri-casuali-senza-generatore.md).

## Programmi di altri sistemi

Un processo avviato con l'opzione `CAN_PLACE` può eseguire un programma scritto per un altro sistema, traducendone le chiamate. Il motivo è nella decisione [0067](../decisions/0067-programmi-linux.md). Il kernel non conosce l'altro sistema.

| Chiamata | Effetto |
|---|---|
| `PlaceMemory` | Aggiunge memoria azzerata a un indirizzo scelto dal programma, tra 64 KiB e 1 TiB. Ogni pagina si occupa al primo uso |
| `PlacePages` | Aggiunge una parte di [pagine da condividere](memoria-condivisa.md#pagine-da-condividere) con altri processi |
| `SealPages` | Rende definitivo il contenuto di quelle pagine, che da allora si può eseguire |
| `ProtectMemory` | Ne cambia i permessi, fino a renderla irraggiungibile, e ne conserva il contenuto |
| `RedirectCalls` | Fa proseguire le istruzioni `syscall` del thread, o `svc #0` su ARM64, in una funzione dello stesso programma, su un altro stack |
| `InterruptProgram` | Porta il thread a una funzione, sullo stesso stack, quando è segnalato un evento o arriva un istante mentre esegue quest'area. Vedere la decisione [0162](../decisions/0162-interruzione-dei-programmi.md) |
| `GetInterrupted` | Indica dove si trovava: istruzione, stack e flag. Gli altri registri sono rimasti com'erano. Su ARM64 vale anche per `RedirectCalls` |

Su ARM64 il programma riprende con `svc #0x81`: istruzione, stack e flag si leggono in cima allo stack, e tutti gli altri registri restano com'erano.

Il kernel non mette mai nulla in quell'area. La memoria non può essere insieme scrivibile ed eseguibile, conta tra le pagine del processo e si restituisce con `Unmap`. 

Una pagina non ancora usata è solo prenotata: la tabella ne conserva i permessi, senza alcun indirizzo, e il processore segnala il primo accesso. Allora il kernel la assegna, azzerata, e il programma riprende. Vale anche quando il primo a usarla è il kernel, per una chiamata. Si può prenotare più di quanto resta, ma una sola richiesta non può superare tutta la memoria concessa al processo. Se le pagine finiscono, il primo accesso termina il programma.

Con l'opzione `COPY_PLACED` un nuovo processo parte con una copia di quest'area di chi lo avvia. Serve a realizzare `fork`. Vale solo tra processi con `CAN_PLACE`; il programma avviato è quello indicato, e il resto della memoria è il suo. Le pagine restano in comune fino alla prima modifica, e quelle da condividere per sempre. La copia avviene a gruppi di 64 pagine. Intanto gli altri thread possono scrivere nella memoria, ma non aggiungere, togliere o cambiare zone: attendono la fine della copia, che quindi contiene ogni zona per intero.

Senza l'opzione i permessi del codice restano quelli del file, e queste istruzioni terminano il programma come ogni istruzione non valida.

## Cambiare zone grandi

Aggiungere, togliere o cambiare molta memoria richiede tempo. Un processo ha perciò due protezioni, spiegate nella decisione [0386](../decisions/0386-zone-di-memoria-a-parti.md):

| Protezione | Chi la prende | Per quanto |
|---|---|---|
| Turno | Chi cambia le zone, o le copia per `fork` | Per tutta l'operazione. Chi attende cede il processore |
| Blocco | Chiunque legga o cambi le tabelle, anche al primo uso di una pagina | Al massimo per 64 pagine. Gli interrupt attendono |

Tra una parte e l'altra gli interrupt arrivano e gli altri thread proseguono. Chi modifica questo codice deve conservare tre regole:

- una pagina tolta torna libera solo dopo che tutti i processori l'hanno dimenticata;
- gli indirizzi di una zona si possono riusare solo alla fine del turno;
- le pagine da condividere si registrano prima di prenotarne gli indirizzi, altrimenti un altro thread potrebbe trovarne una azzerata.

## Rinuncia ai permessi

Con `Confine` un processo si chiude in un recinto, per sempre e con tutti i suoi thread. Serve a chi deve leggere dati non fidati, come una pagina web: prima si prepara, poi rinuncia a ciò che non gli occorre più. Il motivo è nella decisione [0336](../decisions/0336-rinuncia-ai-permessi.md).

| Perde | Conserva |
|---|---|
| Canali, quindi file, rete, finestre, audio e ogni altro servizio | Eventi, code e flussi |
| Avvio e controllo dei programmi | Thread propri |
| Dispositivi, porte e memoria condivisa per i dispositivi | Memoria propria e [pagine da condividere](memoria-condivisa.md#pagine-da-condividere) |
| Data, profilo e sospensione del computer | Lettura della data, numeri casuali, registro |

Gli handle esclusi spariscono e le chiamate escluse rispondono `Rights`. Un oggetto escluso non entra neanche attraverso una coda. La memoria già tra gli indirizzi del processo resta dov'è. Chi sta usando un dispositivo riceve `Busy`.

## Fine di un processo

Un processo finisce quando esce, quando causa un errore o quando viene fermato. Nell'ultimo caso la richiesta ha effetto al ritorno al programma successivo: al più tardi al primo interrupt del timer. Memoria e handle tornano al kernel subito.

Chi ferma un processo può chiedere di fermare anche quelli che ha avviato, e quelli avviati da loro, con `WITH_DESCENDANTS`. Vale anche se il processo è già finito, e chi stava per partire si ferma subito. Serve al gestore delle applicazioni: un comando senza fine non deve restare attivo quando il terminale non c'è più. Senza questa richiesta, come per `kill` in una shell, si ferma solo quello indicato.

Ogni processo ricorda al massimo 32 antenati ancora in uso, i più lontani: annidarne di più non permette di sottrarsi a chi ha avviato l'applicazione.

`leave_program` abbandona le funzioni in corso nel kernel. Chi la chiama non deve possedere blocchi o valori da liberare.

## Prove

Su Linux: lettura dei programmi, anche malformati, spazi di indirizzamento e codifica dei risultati.

In QEMU:

- `processo`: 200 programmi con memoria propria, avvii interrotti dal limite di memoria, 38 programmi fermati a forza; alla fine la memoria libera è quella iniziale;
- `isolamento`: ogni riga della tabella iniziale, mentre un altro processo resta attivo e deve ritrovare i propri dati;
- `servizi`: copie di un processo mentre i suoi thread modificano la memoria, zone grandi che più thread si contendono, tolgono e cambiano insieme, mille istruzioni `syscall` tradotte, indirizzi errati o occupati, pagine nascoste, codice scritto e dati eseguiti;
- `quote`: limite di tempo, tempo diviso tra gruppi, e un programma che ne avvia altri fino al proprio limite mentre gli altri lavorano;
- `thread-programmi`: thread che si coordinano mentre la memoria cambia, stack più grandi del processo, limiti, richieste errate e processi che terminano mentre altri thread lavorano, attendono o leggono una pagina appena tolta.

Le prime due riescono anche con il kernel ottimizzato e con 1 e 8 processori. Lasciando apposta un difetto, la prova fallisce: puntatori non controllati, registri vettoriali non salvati o non azzerati, flag del programma lasciati attivi nel kernel, pagine non restituite.

QEMU 8.2 senza KVM segnala un errore di pagina, e non di protezione generale, quando un programma legge un indirizzo non rappresentabile. Le prove accettano entrambi.

## Limiti attuali

- Le [difese dall'esecuzione speculativa](esecuzione-speculativa.md) dipendono dal processore e hanno limiti propri.
- La libreria standard di Rust risveglia tutti i thread che attendono lo stesso blocco: con molta contesa costa tempo, non correttezza.
- Un processo senza gruppo proprio ottiene più tempo se ha più thread: riguarda solo i componenti di base.
- I limiti si scelgono all'avvio e non si possono cambiare dopo. Non riguardano disco e rete.
- Tra le istruzioni vettoriali i programmi possono usare quelle fino ad AVX2, non AVX-512. Su alcuni processori Intel con il microcodice non aggiornato anche AVX è [vietato](../decisions/0129-istruzioni-avx.md).
- Gli indirizzi casuali dipendono dal processore: senza un generatore proprio si usa il contatore dei cicli, meno imprevedibile.
