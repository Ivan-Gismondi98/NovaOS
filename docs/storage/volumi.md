# Volumi

`nova-volume-manager` trova le partizioni dei dischi e avvia un [servizio dei file](servizio-dei-file.md) per ognuna di quelle in uso. Le scelte e i motivi sono nella [decisione 0024](../decisions/0024-gestore-dei-volumi.md).

```text
programma iniziale ── gestore dei volumi ─┬─ servizio dei file ── partizione 1
                                          └─ servizio dei file ── partizione 2
```

| Parte | Compito |
|---|---|
| `storage/nova-volumes` | Protocollo, elenco dei volumi e regole sui loro stati; si prova su Linux |
| `storage/nova-volume-manager` | Il programma: dischi, avvio e controllo dei servizi |

## Uso

| Richiesta | Effetto |
|---|---|
| Aggiungi disco | Legge la tabella delle partizioni |
| Elenca | Descrive un volume: identificatore, tipo, dimensione, disco e stato |
| Apri | Restituisce un canale verso una cartella, con i diritti indicati. Se il volume non era in uso avvia il servizio |
| Chiudi | Rende permanenti le modifiche, scollega chi usa il volume e avvisa quando ha finito |
| Sblocca | Apre un [volume cifrato](volumi-cifrati.md) con la frase. Senza, il volume risulta bloccato |
| Blocca | Dimentica la chiave di un volume cifrato che nessuno usa |
| Proteggi | Da ora il volume si può solo leggere: ogni scrittura è rifiutata dal driver del disco. Va chiesto prima di aprirlo. Con le [impronte](../decisions/0331-volume-del-sistema-controllato.md) il servizio dei file controlla anche ciò che legge |

I [dischi esterni](dischi-esterni.md) hanno un gestore tutto loro, che li apre in sola lettura.

Un volume si riconosce dall'identificatore della partizione, quindi resta lo stesso se il disco cambia posto.

## Stati

| Stato | Significato |
|---|---|
| Pronto | Nessuno lo usa |
| In uso | Il servizio è attivo |
| In chiusura | Sta salvando le modifiche |
| Interrotto | Il servizio si è fermato da solo: riparte dopo una breve attesa e [ritrova i file aperti](servizio-dei-file.md#se-il-servizio-si-interrompe). Su un disco esterno riparte alla prossima richiesta |
| Non riuscito | Filesystem non utilizzabile, oppure cinque interruzioni ravvicinate. Si riprova ricollegando il disco |
| Non previsto | Tipo di partizione sconosciuto, o identificatore già usato da un'altra |
| Assente | Il disco non c'è. Torna pronto quando viene ricollegato |

Lo spazio totale e libero si chiede al servizio dei file, con un canale qualsiasi del volume.

## Isolamento

- Il driver del disco [limita ogni servizio alla propria partizione](../drivers/dischi.md#parti-di-un-disco).
- Un servizio che si interrompe non tocca gli altri volumi.
- Il gestore non legge i file, ma decide chi può raggiungerli: **il suo canale spetta solo a chi avvia il sistema**.
- Due partizioni con lo stesso identificatore, come in una copia del disco, non si confondono: si usa solo la prima.

## Limiti

| Risorsa | Limite |
|---|---|
| Dischi | 4 |
| Volumi conosciuti | 64 |
| Volumi in uso insieme | 7 |
| Volumi cifrati aperti insieme | 2 |

## Prove

Su Linux: messaggi, passaggi tra gli stati, dischi persi e ritrovati, copie, limiti.

In QEMU, scenario `volumi`:

- permessi per cartella, cartelle assenti, partizione senza filesystem, richieste errate;
- chiusura con client collegati e riapertura;
- disco che scompare durante l'uso e poi torna;
- servizio che si interrompe con dei file aperti, e applicazione che continua a usarli;
- servizio che si interrompe sempre;
- al termine Linux controlla filesystem e contenuti.

## Limiti attuali

- I dischi del sistema richiedono una tabella GPT. MBR e dischi senza partizioni si leggono solo su quelli esterni.
- Nessun programma crea o modifica partizioni.
- La lettura delle partizioni e la concessione di una parte attendono il driver. Se questo si blocca, il gestore dei volumi resta fermo finché il driver non viene sostituito.
