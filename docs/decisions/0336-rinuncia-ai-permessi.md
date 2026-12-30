# 0336 — Un processo può rinunciare per sempre ai propri permessi

- **Stato:** Da rivedere: scelte di dettaglio della prima tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto; i dettagli sono in attesa
- **Riferimenti:** [handle e messaggi](0010-handle-e-messaggi.md), [programmi per Linux](0067-programmi-linux.md), [code tra processi](0323-programmi-che-collaborano.md)

## Contesto

I browser e gli editor basati su Chromium leggono ogni pagina in un processo che, dopo l'avvio, rinuncia a file, rete e schermo. Un difetto nella lettura della pagina non basta così a raggiungere i dati dell'utente. In NOVA OS questi programmi partono con quella protezione spenta, perché il kernel non aveva nulla di equivalente.

Il traduttore dei programmi per Linux si trova nello stesso processo del programma che traduce. Chi ha preso il controllo del programma può scavalcarlo: il divieto deve essere del kernel.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Che cosa si può vietare | **Un solo recinto, uguale per tutti** | Una regola sola si spiega, si prova e non si sbaglia a configurare |
| | Un filtro scelto dal programma, come `seccomp` di Linux | Il kernel dovrebbe eseguire regole scritte da programmi non fidati |
| Che cosa si perde | **Ogni handle che porta a servizi, programmi, dispositivi o memoria per i dispositivi, e le chiamate che li usano** | In NOVA OS file, rete, finestre e audio si raggiungono solo attraverso canali: tolti quelli, non resta una strada |
| | Solo gli handle | Un canale nuovo non porterebbe da nessuna parte, ma lascerebbe più chiamate a disposizione di chi cerca un difetto del kernel |
| Che cosa resta | **Eventi, code, flussi, pagine condivise e thread propri** | Servono a ricevere il lavoro e a restituire il risultato |
| Quando | **Lo decide il processo, dopo l'avvio, e non si torna indietro** | Prima deve leggere i propri file e librerie |
| | Lo decide chi lo avvia | Il programma non riuscirebbe a prepararsi |

## Decisione

- Una chiamata nuova, `Confine`, senza argomenti e senza ritorno. Vale per tutti i thread del processo.
- Il kernel toglie gli handle esclusi, anche quelli usati da un thread in attesa, e da allora rifiuta le chiamate escluse prima di guardarne gli argomenti.
- Un oggetto escluso non entra nemmeno più tardi, per esempio in una coda.
- L'elenco è completo per costruzione: una chiamata o un oggetto nuovi non si compilano finché non si sceglie da che parte stanno.
- Chi sta usando un dispositivo riceve `Busy`: ne raggiungerebbe ancora i registri.

## Conseguenze

- **Il recinto non limita ciò che gli altri fanno per il processo**: se chi gli sta accanto apre un file per lui, il file lo raggiunge. È il modo in cui lavora un browser, e la separazione è quindi forte quanto quel programma.
- La memoria già tra gli indirizzi del processo resta, compresa quella condivisa prima. Chi si chiude deve averla lasciata prima.
- Una chiamata già iniziata da un altro thread finisce, ma non può far entrare un oggetto escluso.
- Un processo chiuso può ancora consumare tempo e memoria, entro i propri limiti, e scrivere nel registro del kernel.
- Non cambia nulla per i programmi attuali: per ora nessuno usa la chiamata. La userà il traduttore dei programmi per Linux, nella tappa successiva.
- Nessuna dipendenza nuova.

## Verifica

Su Linux: gli handle tolti insieme perdono valore, gli altri no.

In QEMU:

- `messaggi`: un programma ostile si chiude mentre un suo thread attende un messaggio, poi prova ogni chiamata esclusa con gli handle che aveva e con argomenti qualsiasi, riusa i vecchi numeri nelle chiamate ammesse e tenta di ricevere da una coda un oggetto escluso. Ogni tentativo è rifiutato; code, flussi, pagine, eventi e thread funzionano;
- `dispositivi`: chi usa un dispositivo non può chiudersi;
- `chiamate`: una parte dei processi esegue le chiamate a caso dall'interno del recinto.
