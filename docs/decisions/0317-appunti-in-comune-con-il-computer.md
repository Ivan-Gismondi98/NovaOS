# 0317 — Appunti in comune con il computer che ospita NOVA OS

- **Stato:** Piano approvato, dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Responsabile del progetto, 29 dicembre 2026: copiare, tagliare e incollare testo tra Windows e NOVA OS nei due versi. I dettagli qui sotto sono scelte di realizzazione
- **Riferimenti:** decisioni [0075](0075-input-delle-finestre.md), [0151](0151-selezione-e-appunti-nei-campi.md) e [0314](0314-claude-code-nel-terminale.md)

## Contesto

Con `cargo nova desktop` NOVA OS vive in una finestra di Windows, ma ha appunti propri. Un link o un codice va riscritto a mano: per esempio quello con cui si accede a Claude Code, che il sito accetta solo da un browser che riconosce.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Canale | Una porta seriale VirtIO, solo in `cargo nova desktop` | È già nel modello dei driver. Nessuna rete, nessuna porta aperta sul computer |
| Driver | Un processo a parte, `drivers/nova-host-text-driver`. Non interpreta il testo e non lo conserva | Dati errati dall'esterno restano lì |
| Che cosa esce | Ogni testo copiato o tagliato, appena succede | In Windows si può incollare subito |
| Che cosa entra | Solo se l'utente incolla in un programma che può farlo, e solo se in Windows c'è qualcosa di più recente | NOVA OS non osserva ciò che l'utente fa in Windows |
| Password | Restano in NOVA OS | Gli appunti di Windows possono avere una cronologia, anche in rete |
| Senza risposta | Dopo 1,5 secondi si incolla il testo di NOVA OS | Un computer lento non deve bloccare le finestre |
| Parte su Windows | PowerShell, aperto da `cargo nova desktop` e chiuso insieme alla finestra | È già in Windows: non si installa nulla |

Un programma senza permesso che chiede gli appunti riceve ancora solo ciò che ha copiato da sé: la domanda a Windows non parte.

Il driver prende il posto di quello dei numeri casuali, che il sistema non usa, perché i moduli all'avvio sono al massimo 16. Una versione installata, o avviata da chiavetta, non lo contiene.

## Alternative

- **Appunti di QEMU.** Per le finestre `gtk` sono sperimentali, e Ubuntu non li compila.
- **Agente `spice-vdagent`.** Un protocollo più ampio, con immagini, file e misure dello schermo, per un uso che chiede solo testo.
- **Una connessione di rete.** Il servizio grafico non ha la rete, e non deve averla.
- **Copiare in NOVA OS ogni testo di Windows appena cambia.** Più semplice, ma consegnerebbe anche ciò che non si vuole incollare lì.

## Conseguenze

- Solo testo, fino a 1 MiB. Immagini e file restano dove sono.
- Fuori da WSL gli appunti restano separati, e un messaggio lo dice.
- Un sistema installato, o avviato da chiavetta, non ha questa funzione.

## Verifica

- Prove delle righe scambiate, anche errate, interrotte o troppo lunghe, nei due versi.
- In QEMU, scenario `appunti-condivisi`: con un altro computer simulato si incolla in RustyTerminal, si copia da lì, vince sempre l'ultimo testo, e si incolla anche se l'altro computer non risponde.
