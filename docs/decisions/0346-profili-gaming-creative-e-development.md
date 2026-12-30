# 0346 — Profili Gaming, Creative e Development

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, cap. 7.3, 41.3-41.5 e Allegato A, cap. 7; [primi tre profili](0285-profili-di-sistema.md), [thread e scheduler](0008-thread-e-scheduler.md), [limiti delle risorse](0032-limiti-delle-risorse.md)

## Contesto

La [decisione 0285](0285-profili-di-sistema.md) ha rinviato tre dei sei profili della specifica finché non avessero un effetto proprio e misurabile. Oggi ogni applicazione aperta riceve lo stesso tempo delle altre, quanti che siano i suoi thread e qualunque finestra sia in uso. Questa regola protegge da un programma invadente, ma non si adatta a tre situazioni: un gioco insieme ad altri programmi, un rendering mentre si fa altro, una compilazione avviata dall'editor.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Alzare la classe dell'applicazione in uso a `Realtime` | Latenza minima | Può togliere tempo ad audio, input e driver: esclusa |
| Lasciare meno tempo al secondo piano, come Prestazioni | Già pronta | Tre nomi per lo stesso effetto |
| Un elenco di giochi, programmi creativi e strumenti di sviluppo | Nessuna scelta per l'utente | Da mantenere, e sbagliato per i programmi nuovi |
| **Cambiare solo come si divide il tempo conteso tra le applicazioni** | Tre effetti distinti e misurabili; nessuno resta fermo | Senza contesa non cambia nulla |

Per sapere quale applicazione è in uso:

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Lo dice l'applicazione | Semplice | Ognuna si dichiarerebbe in uso |
| Lo dice il programma iniziale, avvisato dal servizio grafico | Nessun nuovo diritto | Un passaggio in più a ogni cambio di finestra |
| **Lo dice il servizio grafico, con un diritto che serve solo a questo** | Immediato; il servizio sa già quale finestra riceve la tastiera | Un diritto nuovo, `FOCUS` |

## Decisione

| Profilo | Nelle Impostazioni | Che cosa cambia, se i processori sono contesi |
|---|---|---|
| `Gaming` | Giochi | L'applicazione in uso ha quattro parti di tempo, ogni altra una |
| `Creative` | Creatività | Un'applicazione ha una parte per ogni thread che lavora, fino a quattro, in uso o no |
| `Development` | Sviluppo | Nel tempo di un'applicazione, un suo thread ha otto parti e un thread dei programmi che ha avviato una |

- **Nessuno resta fermo.** I pesi dividono il tempo, non lo tolgono: anche nel caso peggiore ognuno conserva una parte. Se un processore è libero lo usa chiunque.
- **Audio, driver e input non cambiano.** Le classi `Critical` e `Realtime` passano avanti come prima. Il lavoro in secondo piano conserva la quota del profilo Equilibrato, e i suoi thread non contano per `Creative`.
- **Un'applicazione** è un processo avviato con dei limiti, insieme ai programmi che avvia. Vale anche per quelle Linux.
- **Chi può cambiare profilo** resta il solo programma iniziale. La scelta è una preferenza di ogni utente e finisce con la sessione.
- **L'applicazione in uso** è quella della finestra che riceve la tastiera. Il gestore delle applicazioni consegna al servizio grafico un handle del processo senza diritti su di esso; il servizio lo indica al kernel con la chiamata `SetFocus`. Il diritto necessario gli arriva quando le finestre diventano visibili, e lo perde a schermo bloccato. Con quel diritto non può cambiare profilo, data o sospendere il computer. Scrivania e schermata di accesso non sono applicazioni: quando sono in uso nessuna è favorita.
- I valori 4, 4 e 8 sono iniziali. Le applicazioni restano almeno a un quarto di quella favorita.

## Conseguenze

- Servizio grafico e servizi di sistema non rientrano nella sessione: la loro parte non cambia con `Gaming` e `Development`.
- Con `Creative` anche un servizio ordinario con più thread pesa di più, entro lo stesso massimo.
- `Development` protegge il processo principale. In un'applicazione che disegna la finestra con un processo figlio, come VSCodium, quella parte si divide il tempo con le compilazioni come prima.
- Con `Gaming` il servizio grafico può far favorire un'applicazione qualsiasi. È già il componente che decide dove vanno i tasti.
- Mancano la protezione del carico della scheda grafica, prevista dalla specifica per Gaming, la priorità del disco, e una prova con giochi e programmi veri su un computer fisico.
- È reversibile: con gli altri profili tutti i pesi valgono uno, come prima.

## Verifica

Test di `nova-scheduler`: divisione del tempo di ogni profilo, processori liberi sempre usati, nessun thread fermo, conti esatti dopo eventi casuali. Scenario `profili`: programmi veri, tempo misurato dal kernel; ogni misura si ripete con gli altri profili, dove non deve cambiare. Scenario `servizi`: un programma senza il diritto viene rifiutato. Scenario `impostazioni`: le scelte nella pagina arrivano al kernel, e il servizio grafico gli indica l'applicazione in uso.
