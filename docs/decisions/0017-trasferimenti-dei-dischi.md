# 0017 — Trasferimenti dei dischi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** DO, cap. 6 (Fase 8); decisioni [0015](0015-dispositivi-a-blocchi.md) e [0016](0016-memoria-condivisa.md)

## Contesto

La prima versione del protocollo portava un settore per messaggio. Sostituisce solo questa parte della decisione 0015: il resto rimane valido.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dati | Direttamente tra il disco e la memoria del client | Nessuna copia nel driver o nel kernel |
| Memoria | Una per client, collegata una volta e usata per molte richieste | Collegarla richiede di aggiornare le tabelle di isolamento |
| Indicazione dei dati | Primo settore, numero di settori, posizione nella memoria | Un filesystem può usare la memoria come cache |
| Dimensione massima | Dichiarata dal disco, non oltre 1 MiB | QEMU accetta al massimo 1024 pagine per richiesta |
| Diritti | Il driver li verifica prima di usare il disco | Una richiesta contraria ai diritti può bloccare il disco per tutti |
| Versione | Protocollo 2; la 1 non è più accettata | Nessun programma distribuito la usa |

## Conseguenze

- Un client può leggere la propria memoria mentre il disco la modifica: riguarda solo i suoi dati.
- Senza unità di isolamento la memoria tolta al disco è protetta solo dalla correttezza del driver.
- Le richieste restano una alla volta. Più richieste insieme avranno senso quando esisterà una cache.

## Alternative

- **Memoria del driver, condivisa con i client:** ogni client vedrebbe i dati degli altri, oppure servirebbe una copia.
- **Memoria consegnata con ogni richiesta:** più semplice, ma con il costo del collegamento ogni volta.

## Verifica

Test di `nova-block` e scenario `disco`.
