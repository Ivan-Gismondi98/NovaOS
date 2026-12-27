# 0177 — Data e ora regolabili

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, cap. 27.4; decisioni [0029](0029-identita.md) e [0152](0152-pagina-della-rete.md)

## Contesto

La data era quella dell'orologio del computer, letta come UTC. Se era sbagliata non si poteva correggere. Accade di frequente: Windows vi scrive l'ora locale, quindi su un computer con entrambi i sistemi NOVA OS segnerebbe un'ora in più.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si modifica | Una correzione, sommata alla data letta all'avvio | L'orologio del computer appartiene anche agli altri sistemi. Nessuna scrittura nel firmware |
| Dove si somma | Nel kernel, con una nuova chiamata, `CorrectDate` | Ogni programma vede la stessa data senza cambiare nulla |
| Chi può | Un servizio nuovo, l'unico con il diritto di scrittura sull'intero computer | Un programma piccolo, separato da identità e permessi |
| Chi lo chiede | Un amministratore che ha riscritto la password, con un biglietto come per il firewall | La data vale per tutti e compare nei registri |
| Forma della correzione | Assoluta, in secondi | Applicarla due volte, dopo un riavvio del servizio, non cambia il risultato |
| Date ammesse | Dal 2020 al 2099 | Evita gli errori di battitura più gravi |
| Che cosa si scrive | Giorno e ora del luogo scelto dall'utente. Senza il giorno resta quello di oggi | Di solito è sbagliata solo l'ora |
| Quando cambia ciò che si vede | Subito: il servizio grafico ripete l'aspetto a tutti i programmi | La barra altrimenti attenderebbe il minuto successivo |

## Alternative

- **Scrivere nell'orologio del computer.** Cambierebbe l'ora anche a Windows, e servirebbe un accesso al firmware.
- **Scelta «l'orologio contiene l'ora locale».** Risolve solo il caso di Windows. Si può aggiungere in seguito, sopra la stessa correzione.
- **Data dalla rete.** Più comoda, ma richiede di scegliere un server e di inviargli una richiesta a ogni avvio. **È una decisione del responsabile del progetto** e resta da fare.

## Conseguenze

- Il servizio di identità conosce un biglietto in più, valido solo per l'orologio.
- Una data molto avanti fa scadere certificati e copie di sicurezza, tranne l'ultima completa.
- Quando Windows cambia l'orologio del computer per l'ora legale, la correzione va scelta di nuovo.

## Verifica

Su Linux: messaggi, calcolo della correzione, file alterati, ora legale, pagina delle Impostazioni. In QEMU, scenario `fuso-orario`: il computer parte con una correzione già salvata, un amministratore la toglie e poi sceglie giorno e ora, la barra cambia subito e l'utente successivo trova la nuova data. Nello scenario `servizi`, un programma qualsiasi prova a correggerla senza riuscirci.
