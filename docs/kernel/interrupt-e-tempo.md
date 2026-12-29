# Interrupt e tempo

Le scelte e i motivi sono nella [decisione 0006](../decisions/0006-interrupt-e-tempo.md).

## Percorso di un interrupt

```text
timer del processore → nova-hal → time → coda dei lavori → thread dei lavori rinviati
                                           └→ risveglio di un thread o fine del turno
```

1. `nova-hal` salva i registri, conferma l'interrupt e chiama il gestore del kernel.
2. Il gestore estrae i timer scaduti: risveglia i thread in attesa e mette i lavori in coda, poi programma la scadenza successiva.
3. Un [thread](thread.md) dedicato, di classe Critical, esegue i lavori in ordine.

## Componenti

| Parte | Dove | Compito |
|---|---|---|
| Lettura delle tabelle ACPI | `kernel/nova-acpi` | Contatore di riferimento ed elenco dei processori |
| `Clock`, `Pace`, `TimerQueue` | `kernel/nova-time` | Calcolo del tempo dal contatore di riferimento e da quello del processore, ordine delle scadenze |
| Controller, timer, contatore | `kernel/nova-hal` | Accesso all'hardware |
| `time` | `kernel/nova-kernel` | `now`, `after`, `cancel`, `sleep` |
| `deferred` | `kernel/nova-kernel` | Coda dei lavori rinviati |

`nova-acpi` e `nova-time` non contengono codice `unsafe`.

## Contatore del processore

Se il processore dichiara che il proprio contatore ha una frequenza fissa, dopo un secondo l'orologio passa a quello ([decisione 0299](../decisions/0299-orologio-rapido.md)): si legge senza blocchi e senza uscire dalla macchina virtuale. Il contatore ACPI serve a misurarlo e, ogni secondo, a controllarlo. Il messaggio di avvio è `Orologio: contatore del processore a … MHz`.

## Regole

- Un gestore di interrupt non alloca, non scrive sulla seriale e non attende.
- Un lavoro rinviato può allocare e attendere. I lavori si eseguono uno alla volta: uno lungo ritarda gli altri.
- Un blocco (`Lock`) disabilita gli interrupt finché è in uso: va tenuto per poco tempo.
- Ordine dei blocchi: prima l'orologio, poi la coda dei lavori.
- L'orologio e il controller sono lenti da raggiungere, soprattutto in una macchina virtuale. Chi trova subito ciò che attende non legge l'ora, e il timer non si riprogramma se scatterà già prima della nuova scadenza.
- Un timer non scatta mai in anticipo; può scattare in ritardo.

## Errori

| Situazione | Comportamento |
|---|---|
| Contatore ACPI o controller assenti, oppure fermi | Panic con il motivo |
| Il contatore del processore non tiene il passo di quello ACPI, o differisce tra i processori | Messaggio, e l'orologio torna a quello ACPI senza andare indietro |
| Tabella ACPI non valida | Ignorata, con un messaggio |
| Nessun posto per un nuovo timer | `after` e `sleep` restituiscono un errore |
| Coda dei lavori piena | I timer restano in attesa e si riprova dopo un millisecondo |
| Errore segnalato dal controller | Messaggio sulla seriale |
| Numero di interrupt senza gestore | Eccezione, quindi panic |

## Prove

Su Linux: tabelle ACPI alterate o tronche, un'ora di letture con il contatore che ricomincia, ordine e annullamento dei timer; misura del contatore del processore, e uno che cambia passo.

In QEMU, scenario `tempo`: l'orologio non torna indietro e coincide con quello della scheda madre; i timer scattano in ordine; un interrupt arrivato mentre sono disabilitati non va perso. Lo scenario è stato controllato alterando il codice: con una frequenza errata, senza conferma degli interrupt o con blocchi che non li disabilitano, fallisce.

## Limiti attuali

- Tutte le scadenze passano dal primo processore.
- I dispositivi possono inviare solo interrupt MSI-X e MSI: vedere [Dispositivi](dispositivi.md).
- La data è quella letta dal loader all'avvio, con la precisione di un secondo e senza fuso orario; non si può ancora regolare.
