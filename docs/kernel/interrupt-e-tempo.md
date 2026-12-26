# Interrupt e tempo

Le scelte e i motivi sono nella [decisione 0006](../decisions/0006-interrupt-e-tempo.md).

## Percorso di un interrupt

```text
timer del processore → nova-hal → time::on_timer → coda dei lavori → deferred::run_or_wait
```

1. `nova-hal` salva i registri, conferma l'interrupt e chiama il gestore del kernel.
2. Il gestore estrae i timer scaduti e ne mette i lavori in coda, poi programma la scadenza successiva.
3. Fuori dall'interrupt, `run_or_wait` esegue i lavori in ordine. Se non ce ne sono, ferma il processore.

## Componenti

| Parte | Dove | Compito |
|---|---|---|
| Lettura delle tabelle ACPI | `kernel/nova-acpi` | Contatore di riferimento ed elenco dei processori |
| `Clock`, `TimerQueue` | `kernel/nova-time` | Calcolo del tempo e ordine delle scadenze |
| Controller, timer, contatore | `kernel/nova-hal` | Accesso all'hardware |
| `time` | `kernel/nova-kernel` | `now`, `after`, `cancel`, `sleep` |
| `deferred` | `kernel/nova-kernel` | Coda dei lavori rinviati |

`nova-acpi` e `nova-time` non contengono codice `unsafe`.

## Regole

- Un gestore di interrupt non alloca, non scrive sulla seriale e non attende.
- Un lavoro rinviato può allocare. Per ora i lavori si eseguono uno alla volta: uno lungo ritarda gli altri.
- Un blocco (`Lock`) disabilita gli interrupt finché è in uso: va tenuto per poco tempo.
- Ordine dei blocchi: prima l'orologio, poi la coda dei lavori.
- Un timer non scatta mai in anticipo; può scattare in ritardo.

## Errori

| Situazione | Comportamento |
|---|---|
| Contatore ACPI o controller assenti, oppure fermi | Panic con il motivo |
| Tabella ACPI non valida | Ignorata, con un messaggio |
| Nessun posto per un nuovo timer | `after` e `sleep` restituiscono un errore |
| Coda dei lavori piena | I timer restano in attesa e si riprova dopo un millisecondo |
| Errore segnalato dal controller | Messaggio sulla seriale |
| Numero di interrupt senza gestore | Eccezione, quindi panic |

## Prove

Su Linux: tabelle ACPI alterate o tronche, un'ora di letture con il contatore che ricomincia, ordine e annullamento dei timer.

In QEMU, scenario `tempo`: l'orologio non torna indietro e coincide con quello della scheda madre; i timer scattano in ordine; un interrupt arrivato mentre sono disabilitati non va perso. Lo scenario è stato controllato alterando il codice: con una frequenza errata, senza conferma degli interrupt o con blocchi che non li disabilitano, fallisce.

## Limiti attuali

- Un solo processore in uso, anche se la macchina ne ha altri.
- Nessun interrupt dai dispositivi.
- Nessuna data e ora: si misura solo il tempo dall'avvio.
