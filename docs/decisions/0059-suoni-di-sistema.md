# 0059 — Suoni di sistema

- **Stato:** Piano approvato dal responsabile del progetto, dettagli proposti
- **Data:** 26 dicembre 2026
- **Approvata da:** Il Señor, per tappe, profili e origine dei suoni
- **Riferimenti:** specifica REV18 e cap. 27.1; decisioni [0046](0046-servizio-audio.md) e [0047](0047-permessi-audio.md)

## Contesto

Il progetto ha ricevuto 40 suoni con un catalogo in CSV e JSON. Il catalogo originale indica file, nome italiano dell'evento e stato iniziale, ma non un identificatore stabile né il contenuto dei profili.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Posizione | `assets/audio/`, con la struttura ricevuta | I suoni sono dati del sistema, non di un singolo crate |
| Catalogo del sistema | `catalogo.txt`, una riga per evento | Leggibile dai programmi senza librerie esterne; il catalogo originale resta invariato e un test li confronta |
| Identificatore | Categoria ed evento, per esempio `rete.persa` | Il file può cambiare senza toccare chi segnala l'evento |
| Profili | Ogni riga indica il profilo più ridotto che attiva il suono | Ogni profilo comprende il precedente: basta un valore, e non può essere incoerente |
| Integrità | `SHA256SUMS`, controllato da `cargo nova check` | Una modifica accidentale si vede subito |
| Nome del crate | `nova-system-sounds` | `nova-sound` è già il protocollo delle schede audio |
| Preferenze | Testo con versione, un profilo in uso e un solo profilo personalizzato, che ricorda la base e le differenze | Leggibile, e un suono nuovo segue il profilo di base |
| Eventi sconosciuti nelle preferenze | Conservati | Le scelte dell'utente non si perdono cambiando versione del sistema |
| Formati accettati | Solo WAV a 48 kHz, stereo, 16 bit, fino a 10 secondi | Nessuna conversione, quindi un lettore piccolo |
| Servizio | NOVA Sound Manager è un servizio a parte, `suoni`, che usa quello audio come ogni programma | Il servizio audio lavora in tempo reale: non deve leggere file |
| Computer senza audio | Dipendenza facoltativa, `audio?` | Il servizio parte e risponde sempre; chi segnala un evento non deve sapere se c'è una scheda |
| Chi segnala gli eventi | Sistema, servizi e sessione dell'utente; le applicazioni con il permesso `notifiche` solo quattro suoni generici | Un'applicazione non deve poter imitare un avviso del sistema |
| Preferenze | Le conserva il servizio, un file per utente; per il sistema valgono quelle di chi è entrato | Le applicazioni non possono leggerle o cambiarle, e valgono anche per gli eventi fuori dalla sessione |
| Eventi del sistema | Li segnala il programma iniziale, che non attende la risposta | Un difetto dei suoni non deve rallentare o fermare il sistema |
| Prima dell'accesso | Valgono le preferenze dell'ultimo utente | Chi non vuole suoni non ne sente nemmeno all'avvio |
| Spegnimento | Attende la fine del suono, dopo aver salvato tutto | Altrimenti si interromperebbe subito |
| Suoni dell'utente | Il servizio ne conserva una copia già controllata | L'originale resta, e spostare o modificare il file dell'utente non ha effetto |
| Volume | Applicato dal servizio audio a un programma riservato ai suoni di sistema | Nessun secondo calcolo del suono, e vale subito |
| Lettura dei file | A ogni riproduzione | I 40 suoni occuperebbero sempre 8,5 MB di memoria |
| Ripetizioni | Lo stesso evento non si ripete per 500 ms, né mentre il suo suono è in corso | Più eventi uguali insieme indicano una cosa sola |
| Raffiche | Al massimo 4 suoni iniziati in 2 secondi; quelli di Minimal non hanno questo limite | Avvisi ed errori si devono sentire |
| Suoni insieme | Al massimo 2; quello più importante, secondo il profilo, sostituisce il meno importante | Restano riconoscibili e non serve una coda |

## Alternative

- **Leggere il JSON originale:** un solo catalogo, ma serve una libreria nei programmi e mancano identificatori e profili.
- **Catalogo scritto nel codice Rust:** nessuna lettura, ma ogni modifica richiede di ricompilare il servizio.
- **Formato compresso:** meno spazio degli attuali 8,5 MB, ma richiede un decodificatore e modifica i file ricevuti.
- **Coda dei suoni:** nessun suono si perde, ma si sentono in ritardo, quando non indicano più l'evento giusto.

## Conseguenze

- Il repository cresce di circa 4 MB compressi.
- Un evento nuovo richiede il file, la sua impronta e una riga nel catalogo.
- I livelli dei suoni sono molto diversi: in media da -9 a -29 dB. La correzione, senza modificare i file, si decide all'ascolto.
- I limiti alle ripetizioni sono valori di partenza, da confermare all'ascolto.

## Verifica

Test di `nova-system-sounds`; scenari `permessi` e `identita`. L'uso è descritto in [Suoni di sistema](../audio/suoni-di-sistema.md).
