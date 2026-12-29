# 0298 — Stato di Secure Boot nel sistema in funzione

- **Stato:** Da rivedere: scelta con la delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 10; [avvio protetto](0280-avvio-protetto.md), [RustySecurity](0243-rustysecurity.md), [caricatore in Rust](0182-caricatore-in-rust.md), [versioni del sistema](0065-versioni-del-sistema.md)

## Contesto

RustySecurity diceva sempre che Secure Boot manca, senza controllare. Lo stato vero è in due variabili del firmware UEFI, `SecureBoot` e `SetupMode`, e Limine 12 non lo comunica al kernel.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Il kernel chiede le variabili al firmware (`GetVariable`) | Nessuna modifica prima del kernel | Codice del firmware eseguito nel kernel, con memoria scrivibile ed eseguibile. Su alcuni computer blocca il sistema |
| Dedurlo dai registri del TPM | Dato misurato | Serve un TPM, che molti computer e QEMU non hanno |
| **Il programma di scelta legge le variabili e lascia il risultato al kernel** | Le legge quando il firmware è ancora al lavoro, come previsto dallo standard. Funziona con Limine e con il caricatore di NOVA OS | Chi avvia il kernel senza quel programma non sa nulla |

## Decisione

- `nova-boot-selector` legge `SecureBoot` e `SetupMode` e installa una tabella di configurazione UEFI con un identificatore proprio, il mezzo standard per passare dati al sistema.
- Il kernel la cerca tra le tabelle del firmware senza eseguirne il codice, e solo in memoria che la mappa di avvio attribuisce al firmware. Con un BIOS tradizionale la risposta è «spento».
- Gli stati sono tre:

| Stato | Quando |
|---|---|
| Attivo | `SecureBoot` vale 1 e `SetupMode` vale 0 |
| Spento | Il firmware lo dice, non ha queste variabili, o è un BIOS |
| Sconosciuto | Manca la tabella, una variabile non si legge o ha un valore imprevisto, oppure `SecureBoot` è permanente: quella vera la crea il firmware a ogni avvio, una permanente può averla scritta chiunque |

- **Nel dubbio non si dice «attivo».** RustySecurity mostra Protetto solo nel primo caso.
- Lo stato passa dal kernel al programma iniziale e al servizio `sistema`. Il gestore delle applicazioni lo dà solo a RustySecurity. Il kernel lo scrive anche tra i propri messaggi.

## Conseguenze

- È un'informazione, non una protezione: nessuna scelta del sistema dipende da questo stato.
- Con Secure Boot spento, un programma di scelta sostituito può dichiararlo attivo. Con Secure Boot attivo non può essere sostituito.
- Le immagini di prova avviate direttamente da Limine danno «sconosciuto». I dischi installati e la chiavetta UEFI hanno il programma di scelta. Gli aggiornamenti non lo sostituiscono: su un disco installato prima di questa versione resta «sconosciuto».
- Il protocollo di avvio passa alla versione 4: caricatore e kernel vanno aggiornati insieme, come già avviene in ogni versione del sistema.
- Nessuna prova su un computer fisico.

## Verifica

Su Linux, ogni combinazione delle due variabili e ogni contenuto non valido della tabella. In QEMU: `avvio-protetto` (attivo), `versione-nuova` (UEFI, spento), `portatile-bios` (BIOS, spento), `rustysecurity` (sconosciuto) e `rustysecurity-protetto`, in cui la finestra dice che l'avvio è protetto.
