# 0242 — Voce del lettore dello schermo sul supporto di installazione

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** decisioni [0135](0135-lettore-dello-schermo.md), [0172](0172-voce-italiana.md), [0215](0215-installazione-guidata.md) e [0216](0216-riparazione-guidata.md), che completa

## Contesto

Il sistema installato ha una voce italiana, il supporto no: chi non vede non poteva installare o riparare NOVA OS da solo. Inoltre il lettore diceva solo le prime tre righe di una finestra di dialogo, e un riepilogo con molte partizioni restava a metà proprio dove elenca ciò che si perde.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Come si accende | Ctrl+Sistema+Invio, come nel sistema installato | Una scorciatoia sola da ricordare. Un avvio che parla sempre disturberebbe chi non ne ha bisogno |
| Quando parte | Voce e servizio audio partono solo alla prima accensione | Senza lettore il supporto resta com'era: stessa memoria, stessi programmi in esecuzione |
| Quale voce | `voice/nova-voice` compilato per il supporto, con i dati della lingua al suo interno | Sul supporto non c'è un volume con dei file. Resta un programma separato, per la sua licenza |
| Che cosa riceve | La voce soltanto un canale verso il servizio audio, e questo le schede audio | Nessuno dei due vede i dischi o lo schermo |
| Se si interrompe | Riparte, con le attese già usate dagli altri servizi. Dopo troppi guasti si rinuncia | Un difetto della voce non deve fermare un'installazione |
| Che cosa si dice | Tutte le righe di una finestra di dialogo, non più le prime tre | Prima di una conferma si deve sentire tutto ciò che cambia. Tab interrompe la lettura |
| Lunghezza di una frase | Da 256 a 750 byte | L'elenco di ciò che si cancella non entrava. Un messaggio tra programmi ne può contenere 1024 |

Se una finestra supera i 750 byte il testo si accorcia, con i puntini di sospensione, ma il componente a cui risponderebbe Invio si dice sempre.

## Alternative

- **Registrare le frasi.** Servirebbe una registrazione per ogni testo, e i nomi dei dischi non si conoscono prima.
- **Montare sul supporto un volume con i dati della voce.** Aggiungerebbe un filesystem e un servizio dei file all'ambiente, che oggi non ne ha.
- **Accendere sempre la voce.** Si può riconsiderare, per esempio con un suono all'avvio che avvisi che il computer è pronto.

## Conseguenze

- Il supporto contiene un programma con licenza GPL-3.0-or-later. Oggi non viene distribuito: vedere [LICENSES/voce.md](../../LICENSES/voce.md).
- Chi non vede deve sapere da solo che la scorciatoia esiste, e quando il computer è pronto.
- Anche le altre finestre di dialogo del sistema si leggono per intero.

## Verifica

Su Linux: `nova-ui-core`, `nova-window-manager` e `nova-voice`. In QEMU lo scenario `installazione-voce`: con la sola tastiera una persona accende il lettore, installa su un disco che contiene altro e riavvia. Le frasi uscite dalla scheda audio si confrontano con quelle attese, campione per campione, compreso l'elenco di ciò che si cancella.
