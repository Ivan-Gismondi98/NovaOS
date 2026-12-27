# 0104 — RustySettings e applicazioni del sistema

- **Stato:** Piano approvato; piano operativo e dettagli scelti dall'autore durante la delega della notte, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 e le sue precisazioni
- **Riferimenti:** specifica, Fase 13; REV8 e REV15; decisioni [0063](0063-gestore-delle-applicazioni.md), [0101](0101-preferenze-dell-utente.md) e [0103](0103-launcher-e-uscita.md)

## Contesto

Le preferenze esistono, ma le cambia solo un programma di prova. Serve un'applicazione che le cambi e che mostri i permessi delle altre. È la prima che fa parte del sistema, e ha bisogno di diritti che nessun'altra riceve.

## Decisione

Le Impostazioni sono un'applicazione isolata come le altre, nella cartella `/programmi/sistema` del volume del sistema. Il gestore delle applicazioni le riconosce dal posto e dal nome, e consegna loro due canali in più: le preferenze dell'utente e i permessi delle applicazioni.

Dettagli da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Nome mostrato | «Impostazioni»; RustySettings è il nome del programma | Chi le cerca usa la parola comune |
| Applicazioni del sistema | Senza una firma propria | Si aggiornano con il volume del sistema, che nessun programma può scrivere |
| Stesso identificativo | Vince l'applicazione del sistema | Un pacchetto non può prenderne il posto, né riceverne i diritti |
| Richieste al gestore | Solo valutare e scegliere i permessi | Non deve avviare né fermare le applicazioni |
| Finestre | Una sola | Due mostrerebbero le stesse scelte |
| Effetto | Immediato, senza un pulsante per confermare | Ogni scelta si vede subito e si può annullare scegliendo di nuovo |
| Permessi | Un interruttore per ogni permesso dichiarato, valido dal prossimo avvio | L'applicazione riceve i canali quando parte |
| Apertura | Launcher, menu dell'utente, Sistema+I | Tre strade abituali |

## Alternative scartate

- **Pagine dentro alla scrivania.** Un errore in una pagina interromperebbe barra e dock.
- **Un permesso «cambiare le impostazioni» nel manifesto.** Qualsiasi pacchetto potrebbe chiederlo, e l'utente concederlo per sbaglio.
- **Il profilo «sistema» del servizio dei permessi.** Concederebbe molto più di ciò che serve.

## Conseguenze

- Il gestore serve alla scrivania e alle Impostazioni lo stesso ingresso alle preferenze, una richiesta alla volta.
- Le applicazioni aperte insieme passano da 28 a 27: due attese servono ai nuovi canali.
- Una pagina nuova si aggiunge in `graphics/rusty-settings`. Se le serve un altro servizio, va aggiunto anche nel gestore, in modo esplicito.
- L'interruttore per le applicazioni recenti, previsto dalla decisione 0103, è rimandato: per ora si cancellano dal launcher.

## Verifica

Prove di `rusty-settings`, `nova-ui-core`, `nova-desktop` e `nova-launcher` su Linux; scenario `impostazioni`. Il dettaglio è in [Impostazioni](../apps/impostazioni.md#prove).
