# Thread

Le scelte e i motivi sono nella [decisione 0008](../decisions/0008-thread-e-scheduler.md). I thread possono essere 1024 in tutto il computer, vedere la [decisione 0330](../decisions/0330-programmi-con-molti-thread.md).

## Stati

```text
pronto ⇄ in esecuzione → terminato
  ↑            ↓
  └── in attesa
```

| Passaggio | Causa |
|---|---|
| Pronto → in esecuzione | Lo scheduler lo sceglie |
| In esecuzione → pronto | Fine del turno, cessione volontaria o thread più urgente |
| In esecuzione → in attesa | `park`, direttamente o tramite `sleep`, semafori e mutex |
| In attesa → pronto | `unpark` o scadenza |
| In esecuzione → terminato | Fine del lavoro; un thread di servizio ne recupera lo stack |

## Gruppi

Un processo e tutti quelli che avvia possono formare un gruppo, anche dentro un altro. Le scelte e i motivi sono nella [decisione 0032](../decisions/0032-limiti-delle-risorse.md).

- **Tempo**: quando il processore è conteso un gruppo vale quanto un solo thread, quanti che siano i suoi. Un gruppo interno vale quanto un thread di quello che lo contiene.
- **Limite di tempo**, facoltativo: nanosecondi di processore in ogni finestra di 100 ms, sommando tutti i processori. Chi lo raggiunge attende la finestra successiva, e l'eccesso si sconta. Vale anche se il processore è libero.
- **Limite di thread**: comprende quelli dei gruppi interni. Un thread terminato lascia subito il posto.
- I gruppi si possono annidare fino a 8 livelli. Il gruppo sparisce con il suo ultimo thread.

I thread del kernel e i componenti di base non appartengono a un gruppo.

## Profili di sistema

Un profilo cambia come si divide il tempo conteso. Le classi `Critical` e `Realtime` non cambiano, e nessun thread resta senza tempo. Le scelte e i motivi sono nelle decisioni [0285](../decisions/0285-profili-di-sistema.md) e [0346](../decisions/0346-profili-gaming-creative-e-development.md).

I primi tre riguardano il lavoro in secondo piano, cioè le classi `Background` e `Idle`:

| Profilo | `Background` rispetto a un thread interattivo | `Idle` | Limite per il secondo piano |
|---|---:|---:|---|
| `Balanced` | 1/8 | 1/64 | Nessuno |
| `Performance` | 1/32 | 1/256 | Nessuno |
| `Efficiency` | 1/8 | 1/64 | 25 ms ogni 100 ms per processore, anche se è libero |

Il limite si conta su tutti i processori insieme. Chi ha atteso per il limite non recupera poi il tempo a danno delle applicazioni. Lo cambia la chiamata [`SetProfile`](processi.md#chiamate-al-kernel).

Gli altri tre trattano il secondo piano come `Balanced` e cambiano il peso di chi si divide il tempo, che altrimenti è sempre uno:

| Profilo | Chi pesa di più | Peso |
|---|---|---:|
| `Gaming` | Il gruppo dell'applicazione in uso, indicata con [`SetFocus`](processi.md#chiamate-al-kernel) | 4 |
| `Creative` | Un gruppo, secondo i suoi thread `Interactive` che lavorano | da 1 a 4 |
| `Development` | In ogni gruppo, i thread del processo che lo ha aperto, rispetto a quelli dei processi che ha avviato | 8 |

Il peso conta solo tra chi appartiene allo stesso gruppo, o è fuori da ogni gruppo. Le applicazioni di una sessione si confrontano quindi tra loro, e non tolgono tempo ai servizi del sistema.

Quando nessun thread è pronto il processore si ferma con `HLT` fino al prossimo interrupt.

## Componenti

| Parte | Dove | Compito |
|---|---|---|
| `Scheduler` | `kernel/nova-scheduler` | Sceglie thread, processore e durata |
| `Context`, `switch_context` | `kernel/nova-hal` | Salva e riprende i registri |
| `threads` | `kernel/nova-kernel` | `spawn`, `join`, `park`, `unpark`, `yield_now` |
| `sync` | `kernel/nova-kernel` | `Semaphore` e `Mutex` |

Il codice iniziale crea il primo thread e poi diventa il lavoro di riposo del primo processore.

## Regole

- Un thread può essere interrotto ovunque gli interrupt siano abilitati, quindi mai mentre usa un `Lock`.
- `Lock` serve per operazioni brevi e per i dati usati negli interrupt; `Mutex` per quelle lunghe. Non si attende mentre si tiene un `Lock`: il kernel lo verifica e va in panic.
- `park` può ritornare senza motivo: chi lo usa ricontrolla la propria condizione.
- Ordine dei blocchi: orologio, poi coda dei lavori, poi thread. Lo scheduler legge l'ora prima di prendere il proprio.
- Durante un cambio di contesto il blocco dello scheduler passa al thread ripreso, che lo libera. Così nessun altro processore può riprendere un thread non ancora salvato.

## Prove

Su Linux: pesi, turni, limite delle classi prioritarie, affinità, risvegli anticipati, scelta del processore secondo la [topologia](processori.md#topologia), identificativi scaduti, e per i gruppi divisione del tempo, limiti annidati, ripresa alla finestra successiva e fine. Per i profili divisione del tempo, processori liberi e pesi dopo ventimila eventi casuali.

In QEMU, scenario `thread`: 2000 thread brevi senza perdita di memoria, produttori e consumatori, attese con scadenza, suddivisione del tempo su un processore conteso. Riesce anche con il kernel ottimizzato e con 1, 2, 3, 4 e 8 processori.

Controprove: senza interruzione a fine turno o ignorando i risvegli anticipati, lo scenario fallisce. Liberare in anticipo il blocco durante il cambio di contesto invece non fa fallire la prova, perché l'intervallo è di poche istruzioni: quella parte è verificata solo rileggendo il codice.

Scenario `quote`: un gruppo con 4 thread e un quarto di processore ne usa 250 millesimi su due processori quasi liberi; 12 thread di un gruppo e uno solo di un altro ricevono lo stesso tempo.

Scenario `profili`: un programma in secondo piano per processore, da solo e insieme a un'applicazione che non si ferma mai, su due processori. Una misura:

| Profilo | Da solo | Conteso | Applicazioni |
|---|---:|---:|---:|
| `Balanced` | 100% | 11% | 89% |
| `Performance` | 100% | 2% | 98% |
| `Efficiency` | 25% | 11% | 89% |

Lo stesso scenario fa contendere il tempo a programmi tutti ordinari. In grassetto ciò che ogni profilo cambia:

| Profilo | Applicazione in uso, con un'altra uguale | Con quattro thread, insieme a due con uno | Thread di un'applicazione, insieme a otto programmi avviati da lei |
|---|---:|---:|---:|
| `Balanced` | 50% | 33% | 12% |
| `Gaming` | **80%** | 33% | 12% |
| `Creative` | 50% | **67%** | 12% |
| `Development` | 50% | 33% | **50%** |

Nell'ultima colonna, senza `Development`, il valore teorico è un nono, l'11%.

Se il computer che ospita QEMU è molto occupato, i suoi ritardi contano come tempo usato: con `Efficiency` la quota contesa può scendere fino al 7%.

## Limiti attuali

- Il consumo in watt non si può misurare in QEMU. Nessun profilo riguarda scheda grafica e disco.
- `Development` non distingue, tra i processi avviati da un'applicazione, quelli che disegnano la sua finestra.
- Nessuna eredità della priorità nei mutex.
- Un errore in un thread del kernel ferma tutto il sistema.
