# Data e ora del computer

Il servizio `orologio` permette a un amministratore di regolare la data, che vale per tutti gli utenti. Le scelte e i motivi sono nella [decisione 0177](../decisions/0177-data-e-ora.md). Come si usa: [Impostazioni, Data e ora](../apps/impostazioni.md#data-e-ora).

| Parte | Compito |
|---|---|
| `services/nova-clock-protocol` | Messaggi, calcolo della correzione e formato del file; si prova su Linux |
| `services/nova-clock-service` | Il servizio, unico a poter correggere la data e ad avere la cartella `orologio` |
| `services/nova-clock-client` | Accesso al servizio |

## Come funziona

All'avvio il kernel riceve la data dal firmware, che la legge dall'orologio del computer. Il servizio aggiunge a questa data una **correzione** in secondi, con la chiamata `CorrectDate`. L'orologio del computer non viene mai modificato.

1. Le Impostazioni ottengono dal servizio delle identità un biglietto, in cambio della password di un amministratore.
2. Il servizio `orologio` controlla il biglietto e consegna un canale che vale 5 minuti.
3. La nuova correzione si salva in `orologio/correzione.txt`, poi si applica. Entrambe le operazioni sostituiscono quella precedente.
4. Il programma iniziale riceve un avviso e ripete l'aspetto a tutti i programmi: la barra e l'aspetto automatico seguono subito la nuova data.

A ogni avvio, o se riparte dopo un'interruzione, il servizio applica la correzione salvata. Un file alterato si conserva come `correzione.alterato`, compare nel registro delle operazioni e la data torna quella del computer.

## Diritti

| Chi | Che cosa può fare |
|---|---|
| Qualsiasi programma | Leggere la data |
| Sessione, Impostazioni | Sapere se è stata regolata |
| Chi presenta un biglietto di amministratore | Regolarla, dal 2020 al 2099, o tornare a quella del computer |

Nel kernel serve l'handle dell'intero computer con il diritto di scrittura, che riceve solo questo servizio. Il tempo trascorso dall'avvio, usato per attese e scadenze, non cambia mai: regolare la data non allunga un permesso temporaneo né un blocco dopo troppe password errate.

Ogni modifica compare nel [registro delle operazioni](registro-delle-operazioni.md) con il nome dell'amministratore.

## Limiti

- La data non si può leggere dalla rete.
- Se un altro sistema cambia l'orologio del computer, per esempio Windows quando inizia l'ora legale, la correzione va scelta di nuovo.
- Finché il servizio non è partito, all'inizio dell'avvio, il registro delle operazioni usa ancora la data del computer.
- Le copie di sicurezza scadono secondo la data: una scelta per errore molto avanti le fa considerare vecchie. L'ultima completa resta sempre.
