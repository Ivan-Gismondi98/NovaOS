# 0032 — Limiti delle risorse di processi e gruppi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 7.1 e 36; roadmap, Fasi 5 e 9; decisioni [0008](0008-thread-e-scheduler.md), [0009](0009-processi-e-chiamate.md) e [0026](0026-servizi-con-dipendenze.md)

## Contesto

Un processo aveva già un limite di pagine, sottratte a chi lo avvia, e di oggetti. Mancavano due protezioni: un programma con più thread otteneva più processore, e uno che ne avviava altri senza fine poteva occupare tutti i 256 posti del kernel e bloccare il sistema.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| A chi si applica un limite | **A un gruppo: un processo e tutti i suoi discendenti** | Avviare altri programmi non lo aggira |
| | Al singolo processo | Basterebbe avviarne un altro |
| Creazione del gruppo | **All'avvio del processo, da chi lo avvia** | Nessun oggetto nuovo da gestire; il gruppo finisce con il suo ultimo thread |
| | Oggetto separato, a cui aggiungere processi | Più flessibile; si potrà aggiungere quando servirà cambiare i limiti in corsa |
| Gruppi interni | **Contano nel limite di quelli esterni** | Nessuno può concedere più di quanto ha |
| Thread | **Numero massimo, senza riservarli** | Le applicazioni ferme non tolgono posti alle altre |
| Divisione del tempo | **Ogni gruppo vale quanto un thread di chi lo ha avviato** | Il tempo non dipende da quanti thread si avviano |
| Limite di tempo | **Nanosecondi per ogni finestra di 100 ms; l'eccesso si sconta dopo** | Semplice, e la media è esatta anche con più processori |
| Urgenza | **Si può solo abbassare**, tranne con il permesso introdotto dalla decisione [0049](0049-tempo-reale-per-l-audio.md) | Un programma non può passare davanti a chi lo ha avviato |

## Decisione

Come descritto in [Thread](../kernel/thread.md#gruppi) e [Processi](../kernel/processi.md#limiti).

Valori scelti, provvisori: 128 thread per la sessione dell'utente, 64 per ogni applicazione, 16 per il programma di accesso, 8 per un servizio che non ne dichiara. Nessun programma ha per ora un limite di tempo: se il processore è libero, un'applicazione lo può usare tutto.

## Conseguenze

- Una sessione fuori controllo lascia almeno metà dei thread ai servizi, che possono sempre partire.
- I futuri servizi di sicurezza potranno dichiarare un limite di tempo, come chiede la specifica.
- Restano da fare i limiti su disco e rete, e la modifica dei limiti di un programma già avviato.
- La versione della richiesta di avvio passa a 2, quella del protocollo del gestore dei servizi a 4.

## Verifica

Prove di `kernel/nova-scheduler`, `kernel/nova-abi`, `services/nova-supervision` e `services/nova-service-declaration`; `cargo nova run --scenario quote` e `--scenario std`.
