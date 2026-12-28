# Avvio del sistema

Dopo aver preparato memoria, processori e dispositivi, il kernel avvia un solo programma, `services/nova-system`, e gli affida tutto il resto. Le scelte e i motivi sono nella [decisione 0025](../decisions/0025-programma-iniziale.md).

```text
kernel ── programma iniziale ─┬─ gestore dei dispositivi ── driver
                              ├─ gestore dei volumi ── servizi dei file
                              ├─ gestore dei servizi ── registro delle operazioni, identità, permessi, segreti, preferenze, servizio grafico
                              └─ programma di accesso, poi sessione, letti dal disco
```

## Che cosa riceve

Il kernel consegna sul primo canale, con il protocollo `nova_supervision::system`:

1. i parametri di avvio;
2. i programmi caricati insieme al kernel, tranne quello iniziale;
3. i dispositivi trovati;
4. il numero di pagine a disposizione dell'intero sistema: tre quarti della memoria libera.

Nessun altro programma riceve qualcosa dal kernel: ogni diritto parte da qui.

## Ordine di avvio

| Passo | Riceve |
|---|---|
| Gestore dei dispositivi | Tutti i dispositivi, il driver del disco e, se ci sono schede adatte, quelli della rete, dell'audio, dello schermo, delle tastiere, dei mouse e degli schermi tattili. Senza un driver per la scheda grafica si usa lo [schermo del firmware](../drivers/schermi.md#schermo-del-firmware) |
| Gestore dei volumi | Un canale verso il disco e il programma del servizio dei file |
| Gestore dei servizi | I programmi [dichiarati sul disco](gestore-dei-servizi.md#dichiarazione-sul-disco) e, a ogni avvio, le loro cartelle |
| [Schermata di accesso](identita.md#schermata-di-accesso), da `programmi/accesso` | Un canale di accesso alle [identità](identita.md), uno verso il programma iniziale, se c'è uno schermo l'ingresso riservato al servizio delle finestre, `/programmi` in sola lettura e un flusso per l'uscita |
| Sessione, da `programmi/sessione` | La cartella personale come `/dati`, `/programmi` in sola lettura, i canali dell'utente per identità, [permessi](permessi.md), [segreti](segreti.md) e [pacchetti](../apps/pacchetti.md), se c'è uno schermo l'ingresso al servizio delle [finestre](../display/finestre.md#collegamento), quello alle [preferenze](preferenze.md) e un flusso per l'uscita |

Su un disco con [due versioni del sistema](../boot/versioni-del-sistema.md) il kernel indica la partizione da cui è partito: ne derivano il volume di servizi e programmi e quello dei dati. Altrove il parametro `volume=<identificatore>` indica la partizione da cui leggere servizi e sessione. Un altro disco collegato al computer non la può sostituire, a meno che non sia una copia con lo stesso identificatore: finché i programmi non saranno firmati, il controllo si ferma qui.

La sessione e tutte le sue applicazioni hanno al massimo 192 thread, tre quarti di quelli del kernel: anche se un programma ne avvia senza fine, i servizi continuano a lavorare.

Accesso e sessione si alternano finché il programma di accesso termina senza un utente. Se non è sul disco, si apre una sola sessione come ospite.

`userland/nova-session` avvia la scrivania e, con il [gestore delle applicazioni](../apps/gestore-delle-applicazioni.md), i programmi dell'utente. Finché la scrivania non esiste scrive chi è, crea `/dati/appunti.txt` e termina dopo un secondo.

## Interruzioni e chiusura

- Se un componente si interrompe, si chiude ciò che resta, in ordine inverso, e si riparte da capo.
- L'attesa cresce a ogni interruzione. Dopo cinque ravvicinate il programma iniziale rinuncia e il kernel si ferma con un errore.
- Quando la sessione finisce da sola, i servizi dei file salvano le modifiche prima che i driver si fermino. Il kernel [spegne il computer](../kernel/alimentazione.md).

Avvii, servizi esclusi o finiti e sessioni finiscono nel [registro delle operazioni](registro-delle-operazioni.md). Il sistema non attende il registro, tranne alla chiusura, per 5 secondi al massimo.

## Prove

Scenario `sistema`: la prova ferma a turno i quattro componenti e il sistema riparte ogni volta. Sul disco ci sono anche quattro servizi non validi, che vengono esclusi. Poi la sessione termina, nessun oggetto resta occupato e Linux controlla filesystem, cartella dell'ospite e registro delle operazioni.

Scenario `identita`: accessi e sessioni di più utenti. Scenario `accesso`: la vera schermata e il blocco dello schermo, anche dopo un guasto.

Scenario `finestre`: il servizio grafico e una sessione con più programmi. Scenario `riservatezza`: la sessione ritrova il servizio grafico dopo un guasto.

Provati a mano in QEMU:

- avvio senza parametri di prova, due volte con lo stesso disco, prima dell'arrivo degli utenti;
- identificatore di un volume assente: rinuncia dopo cinque tentativi, con il motivo nel registro.

## Limiti attuali

- Un'interruzione di un gestore fa ripartire tutto, sessione compresa. Con un programma di accesso, l'interruzione di una sessione riporta solo all'accesso.
- Se si interrompe il gestore dei volumi, i suoi servizi dei file possono perdere il disco prima di aver salvato. Il filesystem resta coerente, ma le ultime modifiche non confermate possono mancare.
- Si usa solo il disco con il volume del sistema, riconosciuto dal contenuto, e solo con il driver virtuale. Un secondo disco che non risponde può allungare l'avvio di 30 secondi.
- Senza disco l'attesa dura 30 secondi per ogni tentativo.
- La sessione non attende che i servizi siano pronti.
