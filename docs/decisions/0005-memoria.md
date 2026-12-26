# 0005 — Gestione della memoria del kernel

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 8 e Milestone 3; DO, cap. 6 (Fase 3)

## Contesto

Limine consegna tabelle di pagina proprie e una mappa della memoria fisica scrivibile ed eseguibile. La Fase 3 chiede allocatore fisico, tabelle di pagina, allocatore virtuale e, solo dopo, lo heap. Il DO rimanda a quando esisteranno i processi demand paging, copy-on-write, `mmap` e swap.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Pagine fisiche | Due mappe di bit: pagine gestite e pagine libere | Semplice da verificare, riconosce le doppie restituzioni e costa 64 KiB per GiB |
| Primo MiB | Mai assegnato | Alcuni firmware lo usano senza dichiararlo; serve anche ad avviare gli altri processori |
| Tabelle di pagina | Codice proprio in `nova-hal`, quattro livelli, pagine da 4 KiB e 2 MiB | Poche centinaia di righe provate anche su Linux; evita una dipendenza nel punto più delicato |
| Permessi | Una pagina scrivibile non è mai eseguibile: `map` rifiuta la richiesta | Vale per tutto il kernel, senza eccezioni |
| Mappa diretta | Mai eseguibile; in sola lettura per kernel, moduli e tabelle del firmware | Altrimenti si potrebbe modificare il codice da un secondo indirizzo |
| Protezioni del processore | NX obbligatorio; SMEP, SMAP e UMIP se presenti | Separano kernel e pagine utente già prima dei processi |
| Spazio virtuale | Elenco fisso di 128 intervalli liberi, con una pagina non mappata prima di ogni blocco | Non dipende dallo heap e intercetta gli accessi appena sotto un blocco |
| Heap | `linked_list_allocator` 0.10.6, da 256 KiB a 64 MiB | Nessuna dipendenza, codice breve e maturo |
| Accesso condiviso | Blocco proprio con attesa attiva, che disabilita gli interrupt | Un gestore di interrupt non può attendere un blocco preso dal codice interrotto |

La descrizione completa è in [Memoria del kernel](../kernel/memoria.md).

## Alternative

- **Allocatore fisico buddy:** più rapido per i blocchi contigui, ma più complesso. Si può sostituire senza cambiare chi lo usa.
- **Crate `x86_64` per le tabelle:** collaudato, ma aggiunge dipendenze e tipi legati a una sola architettura in tutto il kernel.
- **`talc` per lo heap:** più veloce, con tre dipendenze in più. **`buddy_system_allocator`:** arrotonda ogni richiesta a una potenza di due e spreca memoria.
- **Heap scritto da NOVA:** possibile in seguito, quando le misure ne mostreranno l'utilità.

## Conseguenze

- `nova-kernel` ha la prima dipendenza esterna, con versione bloccata.
- Lo heap cresce ma non restituisce pagine; oltre 64 MiB le richieste falliscono.
- Il tempo di ricerca nello heap cresce con il numero di blocchi liberi.
- Le modifiche alle tabelle valgono solo per il processore corrente: agli altri serve un avviso, introdotto con la [decisione 0007](0007-piu-processori.md).
- Tutte le scelte sono reversibili: nessuna è visibile fuori dal kernel.

## Verifica

I test di `nova-memory` e delle tabelle di pagina girano su Linux. Gli scenari di QEMU da `memoria` a `utente-codice` verificano allocazioni ripetute e accessi vietati. Le controprove sono riportate nella [descrizione](../kernel/memoria.md#prove).
