# NOVA Assistant

Esegue comandi scritti in italiano e passa le domande al [modello locale](../ai/ai-locale.md). Non usa la rete. I motivi delle scelte sono nella [decisione 0381](../decisions/0381-nova-assistant.md).

![NOVA Assistant in NOVA OS: una domanda con la risposta del modello, e i comandi già eseguiti](../design/prototipo/nova-os-assistente.jpg)

*Schermata reale in QEMU, con il modello minuscolo delle prove, che dà sempre la stessa risposta.*

## Che cosa si può scrivere

| Per | Esempi |
|---|---|
| Aprire un'applicazione | «Apri RustyFiles», «Avvia il browser» |
| Aprire una pagina delle Impostazioni | «Apri le impostazioni della rete», «Vai alla pagina Copie di sicurezza» |
| Cercare tra i documenti | «Cerca bolletta», «Trova il documento viaggio» |
| Riordinare una cartella | «Riordina la cartella Viaggi», «Riordina i documenti per data» |
| Fare una domanda | «Come cambio la password?», «Perché il computer è lento?» |

I comandi funzionano subito, anche con l'intelligenza artificiale spenta. Le domande richiedono un modello acceso; senza, la finestra propone comunque la pagina delle Impostazioni di cui si parla.

## Riordinare una cartella

L'assistente apre [RustyFiles](rustyfiles.md) sulla cartella e mostra dove andrebbe ogni file: per tipo, oppure per mese dell'ultima modifica. I file si spostano solo premendo «Sposta», e «Annulla» li riporta dov'erano. Se due cartelle hanno lo stesso nome, serve scrivere anche quella che le contiene, per esempio «Lavoro/Clienti». I motivi sono nella [decisione 0382](../decisions/0382-riordino-delle-cartelle.md).

![RustyFiles in NOVA OS: l'elenco di un riordino, con i pulsanti Annulla e Sposta](../design/prototipo/nova-os-riordino.jpg)

*Schermata reale in QEMU.*

## Che cosa non fa

- Non sposta nulla senza una conferma, e non cancella mai.
- Non esegue ciò che scrive il modello. Se la risposta nomina un'applicazione installata, compare un pulsante per aprirla.
- Non accende il modello e non si dà permessi: si fa solo dalle [Impostazioni](impostazioni.md).
- Non apre RustyShot, che vede lo schermo.

## Limiti

- Riconosce frasi previste, non ogni modo di dirle. Una frase con due comandi non ne esegue nessuno.
- Una risposta alla volta, anche tra finestre diverse.
- Le richieste spariscono quando si chiude la finestra.
