# 0067 — Input delle finestre

- **Stato:** Tappa approvata; dettagli proposti, da approvare con la pull request
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 12: tappa 12.6
- **Riferimenti:** specifica, cap. 17; REV17; Fase 12; decisioni [0050](0050-finestre.md), [0057](0057-dispositivi-di-input.md) e [0062](0062-servizio-grafico.md)

## Contesto

I driver di tastiera, mouse e tocco, le regole delle finestre e quelle dei gesti esistevano, ciascuno provato da solo. Il servizio grafico mostrava le finestre, ma nessuno poteva usarle.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Struttura | `nova-input-manager` trasforma gli eventi dei dispositivi in azioni sulle finestre, senza accesso al sistema. Il servizio grafico legge solo i driver | Tastiera, scorciatoie e gesti si provano su Linux |
| Consegna dei driver | Il servizio dichiara `dispositivo = schermo input`. Tutti i dispositivi di input arrivano come una sola risorsa, che indica anche quanti ne esistono | Il loro numero cambia da un computer all'altro, le risorse di un servizio sono al massimo quattro |
| Dispositivo assente o interrotto | Il servizio parte comunque e richiede il driver che manca, prima ogni 100 ms e poi fino a ogni 2 secondi | Uno schermo senza mouse resta utile |
| Dispositivo perso | Tasti e pulsanti che teneva premuti si considerano rilasciati, senza che valga come un clic | Un cavo staccato non deve chiudere una finestra |
| Movimento del mouse | Un'unità del mouse è un punto, senza accelerazione | Comportamento prevedibile finché mancano le impostazioni |
| Puntatore | Bianco con il bordo scuro, uguale in ogni tema. Lo mostra la scheda grafica; se non può, lo disegna il servizio sopra alle finestre | Si vede su ogni sfondo, e spostarlo non richiede di ridisegnare |
| Quando si vede | Compare con il primo movimento del mouse, sparisce toccando lo schermo | Con le dita non serve |
| Tastiera | Disposizione italiana, con quella americana già pronta. Accento grave e tilde sono su AltGr con `'` e `ì`, come in Linux | La scelta arriverà con le Impostazioni |
| Scorciatoie | Le riconosce il servizio, secondo il profilo, e il programma non le riceve. Quelle che riguardano il contenuto, come Canc, restano al programma | Un programma non deve poter intercettare o imitare i comandi del sistema |
| Sola tastiera | Alt+Tab cambia finestra, Sistema+Su la ingrandisce, Alt+F7 la sposta, Alt+F8 la ridimensiona, Alt+F4 chiede di chiuderla | Il piano richiede ogni operazione anche senza mouse |
| Spostamento da tastiera | Frecce di 16 punti, di 1 con Maiusc; Invio conferma, Esc annulla | Veloce, ma anche preciso |
| Doppio clic sul titolo | Ingrandisce la finestra o la riporta com'era | Abitudine diffusa |
| Gesti | Con tre o più dita decide il profilo. Se il gesto è assegnato, il programma riceve `Cancelled`; l'operazione parte solo quando il gesto si completa | Si può ancora annullare tornando indietro |
| Operazioni senza un componente | Panoramica, desktop, launcher e blocco schermo vengono riconosciuti e annotati nel registro, senza effetto | Appartengono alla Desktop Shell (Fase 13): non si simulano |

## Conseguenze

- Il gestore dei dispositivi può tenere attivi 12 driver invece di 7, e le sue pagine passano da 2000 a 2800.
- `nova-interaction` ha tre operazioni nuove: finestra successiva, sposta e ridimensiona. I profili salvati in precedenza non le contengono e restano validi.
- Un servizio può dichiarare più dispositivi. Quelli esistenti non cambiano.
- Il servizio grafico vede tutto ciò che l'utente scrive. È l'unico, e consegna i tasti solo alla finestra attiva.

## Verifica

Prove di `nova-input-manager`, `nova-window-manager` e `nova-compositor`, e scenario `interazione`. Non sono ancora provati nel sistema completo il distacco di un dispositivo e il puntatore disegnato dal servizio: spettano alla tappa 12.7.
