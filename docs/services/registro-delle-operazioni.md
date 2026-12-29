# Registro delle operazioni

Conserva sul computer le operazioni importanti per la sicurezza. Nulla viene inviato all'esterno. È il primo servizio [dichiarato sul disco](gestore-dei-servizi.md#dichiarazione-sul-disco). Le scelte e i motivi sono nella [decisione 0028](../decisions/0028-registro-delle-operazioni.md).

| Parte | Compito |
|---|---|
| `services/nova-audit-log` | Formato, protocollo, numerazione e limiti; si prova su Linux |
| `services/nova-audit` | Il servizio, unico ad avere la cartella `registro` |

## Formato

Una riga di testo per operazione, in `registro/operazioni.txt`:

```text
42 2026-12-26T01:02:03Z NOVA sessione-avviata mario riuscita
```

| Campo | Significato |
|---|---|
| Numero | Cresce di uno, anche dopo un riavvio: un salto indica righe mancanti |
| Data | UTC, oppure `-` se il computer non la conosce |
| Origine | Servizio che segnala l'operazione, secondo il gestore dei servizi. `NOVA` è il programma iniziale |
| Operazione e oggetto | Nomi di 32 caratteri al massimo: minuscole, cifre e trattini |
| Esito | `riuscita`, `fallita` o `vietata` |

Nei testi non c'è posto per spazi, righe o contenuti: nessuno può scrivere righe false, né registrare per errore una frase o un percorso. Chi segnala un'operazione deve comunque non usare un segreto come oggetto.

## Garanzie

- La conferma arriva quando la riga è sul disco.
- Una riga rimasta a metà dopo un'interruzione viene tolta all'avvio successivo.
- I file sono due, da 256 KiB: quando il primo è pieno sostituisce il precedente. Il registro non può riempire il disco.
- Ogni servizio può registrare 60 operazioni al minuto. Oltre riceve un rifiuto, e una sola riga `limite-superato` segnala che ne mancano. Così un servizio non cancella le tracce degli altri.
- Lo legge solo un amministratore, che riscrive la password in [RustySecurity](../apps/rustysecurity.md). Il servizio delle identità gli consegna un canale da cui non si può scrivere, e la lettura resta registrata.

Dopo un'interruzione chi non ha ricevuto conferma può ripetere la richiesta: la stessa operazione può comparire due volte, con numeri diversi.

## Operazioni registrate

| Operazione | Quando |
|---|---|
| `sistema-avviato`, `sistema-ripartito` | A ogni avvio, normale o dopo un'interruzione |
| `sessione-avviata`, `sessione-terminata` | Inizio e fine della sessione di un utente |
| `schermo-bloccato`, `schermo-sbloccato` | L'utente ha bloccato e poi sbloccato lo schermo |
| `disco-esterno-collegato`, `disco-esterno-tolto` | Un [disco esterno](../storage/dischi-esterni.md) compare o viene tolto durante una sessione |
| `dispositivo-collegato`, `dispositivo-tolto` | Una [scheda](../kernel/dispositivi.md#collegamento-a-computer-acceso) collegata a computer acceso ha un driver pronto, o è stata tolta |
| `scheda-in-attesa`, `scheda-autorizzata`, `scheda-rifiutata` | Una scheda che si può togliere è arrivata e resta [ferma](../drivers/autorizzazione-delle-schede.md), poi qualcuno ha deciso. Un biglietto non valido risulta `scheda-autorizzata`, vietata |
| `scheda-riconosciuta` | Una scheda [ricordata](../drivers/autorizzazione-delle-schede.md#ricordare-una-scheda) si è attivata da sola |
| `scheda-revocata`, `scheda-fermata` | Un amministratore ha tolto l'autorizzazione; l'utente non ha atteso la chiusura di un disco |
| `schede-illeggibili` | L'elenco delle schede ricordate è danneggiato, e vale come vuoto |
| `servizio-escluso` | Una dichiarazione errata, senza dipendenze o con troppe pagine, oppure un programma illeggibile |
| `servizio-finito` | Un servizio è terminato o è stato abbandonato |
| `registro-letto` | Un amministratore ha aperto il registro |
| `accesso`, `account-creato` e altre | Dal servizio di [identità](identita.md#operazioni-registrate) |
| `consenti-…`, `nega-…`, `dimentica-…`, `permessi-alterati` | Dal servizio dei [permessi](permessi.md) |
| `preferenze-alterate` | Dal servizio delle [preferenze](preferenze.md), quando il file di un utente è rovinato |
| `segreti-illeggibili`, `segreti-eliminati` | Dal servizio dei [segreti](segreti.md) |
| `vpn-aggiunta`, `vpn-rimossa`, `vpn-collegata`, `vpn-scollegata` | Dal servizio della [VPN](../network/vpn-wireguard.md#registro) |
| `wifi-collegata` | Dal servizio [Wi-Fi](../network/wifi.md#scelta-della-rete): un utente ha scelto una rete |

## Prove

Su Linux: messaggi errati, date, numerazione dopo un riavvio, righe interrotte in ogni punto, contenuto estraneo, cambio di file e limite per servizio.

In QEMU, scenario `rustysecurity`: un amministratore legge il registro, che non cambia.

Scenari `sistema` e `identita`: il servizio riparte dopo l'arresto di ogni componente. Alla fine Linux controlla che i numeri siano consecutivi e che le operazioni siano quelle attese.

## Limiti attuali

- Chi modifica il disco da un altro sistema può alterare il registro senza lasciare tracce.
- Se il registro non è disponibile il sistema continua: le operazioni compaiono solo nel registro del kernel.
- Se il disco è pieno il servizio si interrompe e, dopo cinque tentativi, viene abbandonato.
- Un utente non può leggere le proprie operazioni senza un amministratore.
