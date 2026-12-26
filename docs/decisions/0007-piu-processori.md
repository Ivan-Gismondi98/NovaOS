# 0007 — Avvio e coordinamento dei processori

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** DO, cap. 6 (Fase 4)

## Contesto

Con interrupt e timer stabili sul primo processore, la Fase 4 chiede di avviare gli altri e di coordinarli.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Avvio | Codice proprio, circa 25 istruzioni, copiato in una pagina sotto il primo MiB | Non dipende dal loader, che è provvisorio |
| Protezioni | Il nuovo processore attiva subito le stesse del primo | Non esegue mai codice del kernel senza |
| Pagina di avvio | Eseguibile solo durante l'avvio, poi rimossa | Riduce il tempo in cui esiste una pagina eseguibile fuori dal kernel |
| Numero massimo | 64 | Un solo intero descrive i processori attivi; si può aumentare |
| Memoria restituita | Prima di riusarla, tutti i processori scartano le traduzioni degli indirizzi | Altrimenti uno potrebbe ancora leggerla o scriverla |
| Attesa di un blocco | Chi attende risponde alle richieste degli altri | Evita che due processori si aspettino a vicenda |
| Panic | Ferma tutti gli altri processori, poi scrive il messaggio | Nessuno altera lo stato dopo l'errore |

La descrizione è in [Processori](../kernel/processori.md).

## Alternative

- **Avvio tramite Limine:** meno codice, ma andrebbe riscritto con NOVA Boot Manager e legherebbe la memoria del loader ai processori in attesa.
- **Scartare solo gli indirizzi interessati:** più veloce, ma più complesso. Si valuterà con le misure.

## Conseguenze

- Restituire memoria coinvolge tutti i processori e costa di più quando sono molti.
- Il codice del kernel non deve attendere a lungo con gli interrupt disabilitati, se non dentro un blocco.
- Topologia, NUMA e core ibridi restano da leggere: serviranno allo scheduler per scegliere dove eseguire.

## Verifica

Scenari `processori` e `liberata-altro`; avvio riuscito anche con 16 processori simulati.
