# Avvio del sistema

Dopo aver preparato memoria, processori e dispositivi, il kernel avvia un solo programma, `services/nova-system`, e gli affida tutto il resto. Le scelte e i motivi sono nella [decisione 0025](../decisions/0025-programma-iniziale.md).

```text
kernel ── programma iniziale ─┬─ gestore dei dispositivi ── driver
                              ├─ gestore dei volumi ── servizi dei file
                              └─ sessione, letta dal disco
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
| Gestore dei dispositivi | Tutti i dispositivi e il driver del disco |
| Gestore dei volumi | Un canale verso il disco e il programma del servizio dei file |
| Sessione, da `programmi/sessione` | `/dati` completa, `/programmi` in sola lettura e un flusso per l'uscita |

Il parametro `volume=<identificatore>` indica la partizione da cui leggere la sessione. Un altro disco collegato al computer non la può sostituire, a meno che non sia una copia con lo stesso identificatore: finché i programmi non saranno firmati, il controllo si ferma qui.

`userland/nova-session` tiene il posto della sessione dell'utente: conta gli avvii in `/dati/avvii.txt` e termina dopo un secondo.

## Interruzioni e chiusura

- Se un componente si interrompe, si chiude ciò che resta, in ordine inverso, e si riparte da capo.
- L'attesa cresce a ogni interruzione. Dopo cinque ravvicinate il programma iniziale rinuncia e il kernel si ferma con un errore.
- Quando la sessione finisce da sola, i servizi dei file salvano le modifiche prima che i driver si fermino. Il kernel scrive che si può spegnere il computer.

## Prove

Scenario `sistema`: la prova ferma a turno i tre componenti e il sistema riparte ogni volta. Poi la sessione termina, nessun oggetto resta occupato e Linux controlla filesystem e contatore.

Provati a mano in QEMU:

- avvio senza parametri di prova, due volte con lo stesso disco: il contatore passa da 1 a 2;
- identificatore di un volume assente: rinuncia dopo cinque tentativi, con il motivo nel registro.

## Limiti attuali

- Un'interruzione fa ripartire tutto, sessione compresa.
- Se si interrompe il gestore dei volumi, i suoi servizi dei file possono perdere il disco prima di aver salvato. Il filesystem resta coerente, ma le ultime modifiche non confermate possono mancare.
- Si usa un solo disco, e solo con il driver virtuale.
- Senza disco l'attesa dura 30 secondi per ogni tentativo.
- Manca lo spegnimento del computer.
- I servizi non sono dichiarati in un file e il [gestore dei servizi](gestore-dei-servizi.md) non è ancora coinvolto.
