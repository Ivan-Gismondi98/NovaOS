# 0215 — Programma grafico di installazione

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, REV6; decisioni [0078](0078-piano-di-installazione.md), [0079](0079-installazione-su-disco.md) e [0082](0082-supporto-di-installazione.md)

## Contesto

Il supporto di installazione funzionava solo con un assistente di prova, che non faceva domande. Mancava il programma con cui una persona sceglie il disco, legge che cosa andrà perso e conferma.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove gira | Nell'ambiente minimo del supporto, senza avviare il sistema completo | Meno programmi hanno accesso ai dischi, e nulla dipende da ciò che contengono |
| Schermo | Lo stesso servizio grafico del sistema installato, con lo schermo bloccato: si vede solo l'assistente, che ha i diritti della schermata di accesso | Nessun nuovo componente con accesso allo schermo |
| Dischi | Li riceve soltanto l'assistente. Il servizio grafico non li vede, neppure se tastiera e disco USB hanno lo stesso driver | Chi disegna non ha bisogno di scrivere sui dischi |
| Scelta iniziale | Accanto a ciò che c'è, se lo spazio libero basta. Con un solo disco adatto è già scelto | La scelta proposta non cancella nulla |
| Conferma | Il riepilogo elenca le partizioni che si perdono, quelle che restano e quelle nuove. Se qualcosa va perso serve anche una spunta, che non vale più se si torna indietro | Una pressione sbagliata non basta a cancellare un disco |
| Tra conferma e scrittura | Si scrive lo stesso piano mostrato. Se il disco è cambiato non si scrive nulla | L'utente ha confermato quello, e non un altro |
| Durante la copia | Non si può interrompere | Un disco a metà non si avvia |
| Se lo schermo si interrompe | Riparte, e l'installazione prosegue | Il lavoro sui dischi è in un thread a parte |

## Alternative

- **Avviare dal supporto il sistema completo, con l'installazione come applicazione.** Permette di provare NOVA OS prima di installarlo, ed è già possibile con la [chiavetta](0164-creazione-della-chiavetta.md). L'assistente però dovrebbe ricevere i dischi da un sistema in cui girano altre applicazioni.
- **Chiedere di scrivere il nome del disco per confermare.** Più severo, ma i dischi non hanno ancora un nome: modello e numero di serie non arrivano fino all'assistente.

## Conseguenze

- Il supporto contiene in più il servizio grafico e tre driver.
- Sul supporto non c'è la voce del lettore dello schermo: chi non vede non può ancora installare da solo. Lo aggiunge la [decisione 0242](0242-voce-sul-supporto.md).
- L'ambiente ha bisogno di più memoria: è provato con 1 GiB.

## Verifica

Vedi [Supporto di installazione](../boot/supporto.md#prove).
