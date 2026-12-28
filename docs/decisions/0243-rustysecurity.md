# 0243 — RustySecurity e lettura del registro delle operazioni

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere. «Chi legge» è confermato
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor il 28 dicembre 2026, solo per «Chi legge»
- **Riferimenti:** specifica, cap. 19 e REV15 (nome); decisioni [0028](0028-registro-delle-operazioni.md) e [0209](0209-pagina-delle-copie-di-sicurezza.md)

## Contesto

La specifica prevede un NOVA Security Center, con il nome RustySecurity. Il registro delle operazioni esiste dalla Fase 9, ma nessuno poteva leggerlo dal sistema: serviva un altro computer.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi legge | Solo un amministratore, che riscrive la password | Il registro contiene i nomi di tutti e i loro orari |
| Chi controlla | Il servizio delle identità, che chiede al registro un canale di sola lettura e lo consegna | È l'unico che conosce ruoli e password. Il registro resta semplice: accetta la richiesta solo da lui |
| Che cosa si può fare | Leggere, dalla più recente. Non scrivere né eliminare | Chi ha qualcosa da nascondere non deve poterlo fare da qui |
| Traccia | Ogni apertura si registra come `registro-letto` | Anche leggere gli orari degli altri è un'operazione da ricordare |
| Ricerca | Le parole si cercano in ciò che si legge di ogni operazione, da Invio e non a ogni lettera | Cercare rilegge il registro, che può essere lungo. Aggiunta dopo la prima versione |
| Protezioni | Una pagina che dice anche ciò che manca: disco non cifrato, Secure Boot assente | Un elenco di sole voci positive darebbe una sicurezza che non c'è |
| Modifiche | Nessuna: per quelle ci sono le Impostazioni | Due posti per la stessa scelta possono dire cose diverse |
| Canali | Identità, firewall e versioni in sola lettura, stato della rete | Non riceve copie di sicurezza, preferenze, documenti o schede |
| Applicazioni insieme | Da 22 a 21 | I canali di RustySecurity occupano due dei 64 posti di un'attesa del kernel |

Le righe arrivano a gruppi di 1000 byte al massimo, dalla fine del file verso l'inizio: aprire il registro costa poco anche quando è pieno.

## Alternative

- **Consegnare a RustySecurity il file del registro.** Dovrebbe avere una cartella del sistema, e la password non la controllerebbe nessuno.
- **Una pagina delle Impostazioni.** Le Impostazioni hanno già molti canali: aggiungere la lettura del registro a chi può cambiare il sistema è l'opposto di ciò che serve.
- **Lasciar leggere a ognuno le proprie operazioni.** Si può aggiungere: il registro dovrebbe filtrare per utente prima di rispondere.

## Conseguenze

- Il protocollo del registro ha quattro messaggi in più, quello delle identità uno.
- Chi aggiunge un'operazione al registro dovrebbe aggiungerne il nome in `graphics/rusty-security/src/text.rs`. Se lo dimentica, l'operazione si vede lo stesso.
- Le righe di un elenco possono avere un simbolo al posto dell'icona a colori di un'applicazione.

## Verifica

Su Linux: `nova-audit-log`, `nova-identity-protocol` e `rusty-security`. In QEMU: scenario `rustysecurity`, più quelli dei servizi modificati.
