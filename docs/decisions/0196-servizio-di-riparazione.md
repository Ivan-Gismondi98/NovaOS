# 0196 — Servizio che ripara i dischi esterni

- **Stato:** Approvata
- **Data:** 27 dicembre 2026
- **Approvata da:** Il Señor, responsabile del progetto, con il piano della finestra di riparazione. Le scelte tecniche qui sotto sono di Claude
- **Riferimenti:** decisione [0193](0193-riparazione-che-elimina.md); [Riparazione dei dischi esterni](../storage/riparazione-dischi.md)

## Contesto

La decisione 0193 chiede una finestra per esaminare, recuperare, eliminare e riparare. Per farlo bisogna leggere e scrivere direttamente una partizione, un diritto che nessuna applicazione deve avere.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Chi accede al disco | **Un programma separato, avviato solo quando serve** | La finestra non raggiunge mai il disco. Un errore del programma non ferma il gestore dei volumi |
| | La finestra | Un'applicazione con un errore potrebbe cambiare qualunque file |
| | Il gestore dei volumi | Un disco difettoso, o un lavoro lungo, fermerebbe gli altri dischi |
| Diritto di riparare | **Separato da quello di usare i dischi** | Le applicazioni che ricevono i dischi esterni non lo ottengono, e non possono chiederlo |
| | Compreso | RustyFiles potrebbe scavalcare il servizio e le sue conferme |
| Conferma | **Un numero che vale una volta, dato solo dopo la prova in memoria** | Si elimina solo ciò che è appena stato descritto, e un messaggio ripetuto non ha effetto |
| | Una semplice richiesta | Potrebbe riferirsi a un elenco ormai superato |
| Richieste durante un lavoro | **Risposta immediata, e stato da rileggere** | La finestra resta utilizzabile, e può interrompere un esame o un recupero |
| | Risposta alla fine | La finestra si bloccherebbe per minuti |
| Recupero interrotto | **La cartella ha «(incompleto)» nel nome fino alla fine** | Non sembra mai completa |
| Rapporto non scrivibile | **Non si elimina nulla** | Il rapporto è una delle condizioni della 0193 |

## Conseguenze

- Il servizio non può sapere se l'utente ha davvero confermato: spetta alla finestra, l'unica ad avere il canale.
- Mentre si ripara un volume, nessun altro lo può aprire e il suo disco non si può preparare né dividere.
- La finestra si realizza in una parte successiva. Fino ad allora il servizio lo usano solo le prove.

## Verifica

Prove di `storage/nova-disk-repair` su Linux, con `e2fsck`; scenari `riparazione-esterna` e `dischi-esterni` in QEMU.
