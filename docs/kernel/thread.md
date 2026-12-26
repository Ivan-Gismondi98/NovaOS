# Thread

Le scelte e i motivi sono nella [decisione 0008](../decisions/0008-thread-e-scheduler.md).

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

## Componenti

| Parte | Dove | Compito |
|---|---|---|
| `Scheduler` | `kernel/nova-sched` | Sceglie thread, processore e durata |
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

Su Linux: pesi, turni, limite delle classi prioritarie, affinità, risvegli anticipati, scelta del processore e identificativi scaduti.

In QEMU, scenario `thread`: 2000 thread brevi senza perdita di memoria, produttori e consumatori, attese con scadenza, suddivisione del tempo su un processore conteso. Riesce anche con il kernel ottimizzato e con 1, 2, 3, 4 e 8 processori.

Controprove: senza interruzione a fine turno o ignorando i risvegli anticipati, lo scenario fallisce. Liberare in anticipo il blocco durante il cambio di contesto invece non fa fallire la prova, perché l'intervallo è di poche istruzioni: quella parte è verificata solo rileggendo il codice.

## Limiti attuali

- Nessun processo e nessun codice utente.
- Nessuna eredità della priorità nei mutex.
- I registri in virgola mobile non vengono salvati: il kernel non li usa.
- Un errore in un thread del kernel ferma tutto il sistema.
