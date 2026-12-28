# 0216 — Programma grafico di riparazione

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, REV6; decisioni [0081](0081-riparazione.md), [0193](0193-riparazione-che-elimina.md), [0211](0211-rustydisks.md) e [0215](0215-installazione-guidata.md)

## Contesto

Le correzioni per un disco che non si avvia esistevano già, ma le eseguiva un assistente di prova, tutte di seguito e senza chiedere nulla. Un comando di riparazione unico sarebbe comodo, però l'utente non saprebbe che cosa cambia sul suo disco.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove si trova | Nella stessa finestra dell'installazione, con un secondo pulsante all'inizio | Un solo supporto e un solo programma con accesso ai dischi |
| Correzioni | Una alla volta, scelte dall'utente. Dopo ognuna il disco si esamina di nuovo | Si vede l'effetto di ciò che si è fatto, e ci si può fermare |
| Ordine | Con la tabella delle partizioni danneggiata si può solo correggere quella | Le altre scrivono in posti che si trovano grazie alla tabella |
| Conferma | Ogni correzione dice che cosa cambia e che cosa resta. Il pulsante già scelto è «Indietro» | Una pressione di troppo non scrive nulla |
| Documenti | Prima un controllo che legge soltanto. Si corregge solo se non si perde nulla | Rispetta la regola approvata: niente si elimina senza averlo mostrato e confermato |
| Parti irrecuperabili | Si vede l'elenco. L'eliminazione da qui non esiste: si usa RustyDisks da un altro computer | Eliminare va fatto dopo aver copiato ciò che si legge, e dal supporto non c'è ancora un posto dove copiarlo |
| Tra esame e scrittura | Se il disco è cambiato non si scrive nulla | Come per l'installazione |

## Alternative

- **Un solo pulsante «Ripara tutto».** Più semplice, ma mette insieme una correzione innocua e una reinstallazione.
- **La finestra di RustyDisks dentro il supporto.** Permetterebbe anche di copiare i file e decidere sulle parti perse. Serve prima una destinazione: i dischi USB qui non si usano, per non toccare quelli dell'utente.

## Conseguenze

- Chi ha un solo computer e un file irrecuperabile può reinstallare NOVA OS, che non dipende dai documenti. Per salvare i file danneggiati gli serve un secondo computer.
- L'assistente contiene anche il codice che controlla ext4.

## Verifica

Vedi [Supporto di installazione](../boot/supporto.md#prove).
