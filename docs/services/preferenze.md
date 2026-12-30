# Preferenze degli utenti

Il servizio `preferenze` conserva le scelte di ogni utente e le fa arrivare a finestre, cornici e sfondo. Le scelte e i motivi sono nella [decisione 0101](../decisions/0101-preferenze-dell-utente.md).

![La stessa scrivania di NOVA OS in QEMU prima e dopo il cambio di tema: due finestre chiare in NOVA Pure, le stesse due scure in NOVA Deep Blue](../design/prototipo/nova-os-preferenze.jpg)

*Schermate reali in QEMU: una sola scelta cambia le due applicazioni, le cornici e lo sfondo.*

| Parte | Compito |
|---|---|
| `services/nova-preferences` | Preferenze, formato del testo e messaggi; si prova su Linux |
| `services/nova-preferences-service` | Il servizio, unico ad avere la cartella `preferenze` |
| `services/nova-preferences-client` | Accesso al servizio per sessione, identità e programma iniziale |

## Che cosa si può scegliere

| Nome nel file | Valori | Iniziale |
|---|---|---|
| `tema-chiaro` | `pure` | `pure` |
| `tema-scuro` | `cosmic`, `deep-blue` | `cosmic` |
| `aspetto` | `chiaro`, `scuro`, `automatico` | `chiaro` |
| `chiaro-dalle`, `scuro-dalle` | Ora, come `07:00` | `07:00`, `19:00` |
| `colore` | `tema`, oppure un colore come `#1f6feb` | `tema` |
| `contrasto` | `normale`, `aumentato` | `normale` |
| `testo` | Da `100%` a `200%` | `100%` |
| `movimento` | `completo`, `ridotto`, `spento`: le [animazioni](../decisions/0137-animazioni.md) di finestre e menu | `completo` |
| `trasparenza` | `auto`, `accesa`, `spenta` | `auto`, che accende la [trasparenza](../decisions/0105-trasparenza-delle-superfici.md) se il computer è abbastanza veloce |
| `dock` | `tema`, `basso`, `lato` | `tema` |
| `dimensione-dock` | Da `80%` a `140%` | `100%` |
| `pulsanti-finestre` | `sinistra`, `destra` | `sinistra` |
| `lettore-schermo` | `spento`, `acceso`. Ctrl+Sistema+Invio lo cambia fino alla scelta successiva, senza salvare: vedere [Lettore schermo](../design/componenti.md#lettore-schermo) | `spento` |
| `ingrandimento` | `100%`, `125%`, `150%`, `200%`: quanto [ingrandire tutto](../decisions/0170-ingrandimento.md) oltre al valore del sistema | `100%` |
| `fuso-orario` | Nome IANA di uno dei 46 luoghi proposti dalle [Impostazioni](../apps/impostazioni.md#data-e-ora), per esempio `Asia/Tokyo` | `Europe/Rome` |
| `spegni-schermo` | Come `blocco-automatico`, per [spegnere gli schermi](../decisions/0171-spegnimento-dello-schermo.md) | `15` |
| `blocco-automatico` | Minuti senza usare il computer: `1`, `5`, `10`, `15`, `30`, oppure `mai`. Vale per chi ha una password | `10` |

Con un colore scelto dall'utente il testo dei pulsanti diventa bianco o nero, secondo quale si legge meglio. Tastiera e suoni arrivano con le rispettive tappe.

## Dalla scelta allo schermo

```text
sessione ── cambia ──> preferenze ── avviso ──> programma iniziale ── aspetto ──> servizio grafico ──┬── cornici e sfondo
                           │                                                                       └── evento Styled ──> applicazioni
                       file dell'utente
```

1. La sessione invia una o più scelte. Il servizio le controlla insieme: se una non va bene non ne applica nessuna.
2. Salva il file, poi avvisa il programma iniziale, che sa chi usa il computer.
3. Il servizio grafico risolve l'aspetto automatico con l'orologio del computer, che ricontrolla ogni minuto. Cambia cornici e sfondo e avvisa i programmi.
4. Ogni programma si ridisegna. Uno che non risponde conserva l'aspetto precedente senza fermare gli altri.

Una finestra appena aperta conosce l'aspetto prima di disegnare.

## Chi può fare che cosa

| Chi | Permette |
|---|---|
| Programma iniziale | Leggere le preferenze di chi usa il computer e consegnare un canale alla sua sessione |
| Identità | Eliminare le preferenze insieme all'utente |
| Sessione | Leggere e cambiare solo quelle del proprio utente |
| [Impostazioni](../apps/impostazioni.md) | Come la sessione, per conto della quale le cambiano |
| Altra applicazione | Nessun canale: riceve tema, colore, contrasto, dimensione del testo, movimento e trasparenza |

Il servizio grafico accetta un aspetto soltanto dal programma iniziale. Se una sessione o un'applicazione prova a inviarlo, chiude il collegamento.

Alla fine della sessione la scrivania torna ai valori iniziali, così chi arriva dopo non trova l'aspetto di un altro.

## File

`preferenze/<numero dell'utente>.txt` contiene una scelta per riga, dopo `versione = 1`. Una modifica si scrive in un secondo file, che poi sostituisce il primo: dopo uno spegnimento improvviso si trova la versione precedente oppure la nuova.

Se il file è rovinato valgono i valori iniziali. L'originale diventa `<numero>.alterato` e nel [registro delle operazioni](registro-delle-operazioni.md) compare `preferenze-alterate`. Le preferenze dell'ospite restano in memoria e spariscono con la sessione.

La riga `energia` contiene il [profilo di sistema](../kernel/thread.md#profili-di-sistema): `equilibrato`, `prestazioni`, `efficienza`, `giochi`, `creativita` o `sviluppo`. Il programma iniziale lo comunica al kernel, e alla fine della sessione torna a quello equilibrato. Se la riga manca vale `equilibrato`.

### Applicazioni preferite e recenti

`preferenze/<numero dell'utente>-applicazioni.txt` contiene le applicazioni preferite, quelle recenti e le [parti nascoste](../design/NOVA_EDIT_MODE.md#parti-nascoste) della scrivania, con il loro [ordine](../design/NOVA_EDIT_MODE.md#ordine-delle-parti), scritte e protette allo stesso modo. Raccontano che cosa usa una persona: le legge soltanto la sua sessione. Il programma iniziale, che pure conosce l'aspetto, riceve un rifiuto. Chi non ha ancora scelto trova RustyFiles e Impostazioni, se sono installate.

### Cartelle del dock

`preferenze/<numero dell'utente>-cartelle.txt` contiene i percorsi delle cartelle [trascinate nel dock](../apps/scrivania.md#trascinare-dalle-finestre), quattro al massimo, relativi ai documenti dell'utente. È scritto e protetto allo stesso modo, e lo legge soltanto la sessione.

### Notifiche

`preferenze/<numero dell'utente>-notifiche.txt` contiene Non disturbare e le applicazioni silenziate, venti al massimo. Anche queste le legge soltanto la sessione. Le [notifiche](../apps/scrivania.md#notifiche) non si salvano.

### Gesti

`preferenze/<numero dell'utente>-gesti.txt` contiene [profilo e gesti](../design/NOVA_INTERACTION_SETTINGS.md). Il programma iniziale li consegna al servizio grafico. Le applicazioni non li conoscono.

## Se un servizio si interrompe

- **Preferenze:** finestre e aspetto restano com'erano. La sessione chiede un nuovo canale al programma iniziale.
- **Servizio grafico:** il programma iniziale gli consegna di nuovo l'aspetto. Può comparire per un istante quello iniziale.
- Senza il servizio delle preferenze il sistema si usa con i valori iniziali.

## Prove

| Verifica | Dove |
|---|---|
| Formato, valori errati, modifiche tutte o nessuna, orari dell'aspetto automatico | Linux, `nova-preferences` |
| Dopo un cambio di tema il ridisegno parziale coincide con quello completo | Linux, `nova-compositor` |
| Due finestre, cornici e sfondo coincidono con le immagini attese dopo ogni cambio | QEMU, scenario `preferenze` |
| L'aspetto automatico sceglie chiaro o scuro secondo l'ora | QEMU |
| Un'applicazione e una sessione non possono imporre un aspetto né leggere le preferenze altrui | QEMU |
| Ogni utente ha il proprio fuso orario; cambiarlo sposta subito l'orologio e l'aspetto automatico | QEMU, scenario `fuso-orario` |
| Il servizio interrotto a metà di una richiesta torna con le stesse preferenze | QEMU |
| Le scelte fatte nelle Impostazioni valgono subito e restano sul disco | QEMU, scenario `impostazioni` |
| Le applicazioni preferite restano dopo un riavvio | QEMU, scenario `launcher` |
| Le cartelle trascinate nel dock restano sul disco | QEMU, scenario `dock`, con controllo da Linux |
| Non disturbare e applicazioni silenziate restano sul disco | QEMU, scenario `notifiche` |
| I gesti scelti valgono subito, solo per quell'utente, e restano sul disco | QEMU, scenario `gesti` |
| Un file rovinato dà i valori iniziali e lascia una nota nel registro | QEMU, con controllo del disco da Linux |
| Il computer si riavvia di colpo durante salvataggi continui: si trova una scelta intera | QEMU |
| Dopo il riavvio l'utente ritrova il proprio aspetto; un altro utente e l'ospite hanno i valori iniziali | QEMU |

Il confronto ammette 2 su 255 per colore e 8 punti isolati, come per i [componenti](../design/componenti.md#che-cosa-dimostrano-le-prove). Nessuna di queste verifiche richiede uno schermo tattile fisico. Il riavvio improvviso cade in un momento diverso a ogni prova e non copre da solo tutti i casi: quelli del filesystem sono provati [a parte](../storage/filesystem.md).

## Limiti attuali

- In QEMU il passaggio tra chiaro e scuro si prova cambiando fuso orario, non aspettando l'ora stabilita.
- Cornici e sfondo cambiano un istante prima del contenuto delle finestre, che ogni programma ridisegna da sé.
- Leggere lo sfondo nuovo ferma l'input per un momento.
- Una preferenza introdotta da una versione successiva si perde se quella precedente salva di nuovo il file.
