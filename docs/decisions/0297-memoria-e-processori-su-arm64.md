# 0297 — Memoria, interrupt e più processori su ARM64

- **Stato:** Da rivedere: scelta con la delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fase 18; [memoria](0005-memoria.md), [decisione 0296](0296-kernel-su-arm64.md)

## Contesto

I computer ARM64 non hanno un solo modo di descrivere l'hardware, di gestire gli interrupt e di avviare i processori. Bisogna scegliere da dove cominciare senza chiudere le altre strade.

## Alternative

| Tema | Scelta | Altre possibilità |
|---|---|---|
| Descrizione dell'hardware | **ACPI**, già letta dal kernel e usata dai portatili con Windows e dai server | Device Tree, usato dalle schede come il Raspberry Pi: richiede un altro lettore |
| Controller degli interrupt | **GICv3 e GICv4**, presenti nei computer recenti | GICv2, delle schede più vecchie |
| Timer | **Virtuale** al livello 1, quello fisico del livello 2 al 2 | Fisico anche al livello 1, dove un gestore di macchine virtuali può riservarselo |
| Livello di eccezione | **Quello scelto dal loader**: 1, oppure 2 con VHE | Scendere sempre all'1: più codice e nessuna possibilità di gestire macchine virtuali |
| Processori e spegnimento | **PSCI**, indicata da ACPI | Registri propri di ogni produttore |
| Traduzioni da scartare | **Istruzione che raggiunge tutti i processori** | Messaggi con risposta, come su x86-64 |

## Decisione

- Le scelte in grassetto. Se una parte manca, il kernel si ferma con il motivo.
- **Nessuna pagina scrivibile è eseguibile**, sia nelle tabelle sia con il controllo del processore (`WXN`). Le pagine dei programmi non sono mai eseguibili dal kernel, né leggibili dove c'è PAN.
- Il codice di avvio dei processori sta in una pagina mappata in esecuzione solo per quel tempo.
- **Un processore acceso che non risponde ferma il kernel.** Su x86-64 si può riportarlo allo stato iniziale; PSCI non lo permette, e in ritardo potrebbe usare i dati preparati per un altro.
- La HAL riceve dal kernel ciò che dicono le tabelle: contatore, registri del controller, modo di chiamare il firmware. x86-64 ignora ciò che non la riguarda.

## Conseguenze

Il kernel comune arriva al primo thread anche su ARM64. Il Raspberry Pi 4 e le schede con le sole tabelle Device Tree non sono supportati. Aggiungerli non cambia l'interfaccia.

I processori con gli interrupt disabilitati non si possono fermare subito dopo un panic: il messaggio resta corretto, ma per poco possono continuare a lavorare.

Durante la prova del tempo è emerso un errore comune alle due architetture: la schermata di avvio occupava un timer per un minuto anche senza uno schermo. Ora non lo fa.

## Verifica

`arm64-memoria`, `arm64-tempo`, `arm64-thread`, `arm64-processori` e `arm64-virtualizzazione` eseguono le stesse prove di x86-64. Da `arm64-liberata` a `arm64-utente-codice` il processore deve rifiutare l'accesso. Le tabelle ACPI alterate si provano su Linux.
