# Spegnimento, riavvio e sospensione

Quando il programma iniziale finisce, tutti gli altri programmi sono chiusi e i dischi hanno salvato i dati. Il kernel allora spegne il computer, oppure lo riavvia se il programma lo ha chiesto. Le scelte e i motivi sono nella [decisione 0083](../decisions/0083-spegnimento.md).

| Operazione | Come |
|---|---|
| Riavvio | Registro indicato dalla tabella FADT del firmware, poi quello usato da quasi tutti i PC |
| Spegnimento | Registri di controllo dell'alimentazione indicati dalla FADT, con i valori dell'oggetto `_S5_` della tabella DSDT |

`kernel/nova-acpi` legge le tabelle e `kernel/nova-hal` scrive nei registri. Se lo spegnimento non è possibile, il kernel lo scrive e si ferma: si può premere il pulsante senza perdere nulla.

## Sospensione

La memoria resta accesa e tutto il resto si spegne (ACPI S3). Al risveglio i programmi continuano da dove erano. Le scelte e i motivi sono nella [decisione 0286](../decisions/0286-sospensione-in-memoria.md).

| Passo | Chi | Che cosa fa |
|---|---|---|
| 1 | Programma iniziale | Blocca lo schermo |
| 2 | Gestore dei dispositivi | [Ferma i driver](../drivers/gestore-dei-dispositivi.md#sospensione-del-computer), che lasciano i dispositivi |
| 3 | Kernel, `Suspend` | Rifiuta se un dispositivo è in uso. Salva la configurazione PCI |
| 4 | Kernel | Un thread per processore ne salva il contesto; tutti tranne il primo si fermano |
| 5 | Primo processore | Scrive nella tabella FACS da dove riprendere e nei registri i valori di `_S3_` |
| 6 | Firmware, al risveglio | Riprende dal codice di avvio dei processori, che il kernel riusa |
| 7 | Kernel | Ripristina processori, interrupt, timer, isolamento e configurazione PCI |
| 8 | Programma iniziale | Fa ripartire i driver, anche se la sospensione non è riuscita |

**Regole da rispettare** quando si cambia `kernel/nova-kernel/src/suspend.rs`:

- Nessuno usa un dispositivo e nessuno può cominciare a usarlo, dal passo 3 al 7.
- Un processore si ferma con la cache già scritta in memoria e senza lock del kernel. Il primo attende che gli altri siano fermi.
- Il codice di ripresa usa la stessa pagina sotto il primo MiB riservata all'avvio. Un solo processore alla volta la attraversa.
- L'orologio non conta il riposo: le attese dei programmi riprendono da dove erano. La data sì: la differenza si legge dall'orologio della scheda madre.

**Tempo.** La data ha la precisione di un secondo per ogni sospensione.

**Processori fermi.** Senza sospensione, un processore senza lavoro si ferma con `HLT` fino al prossimo interrupt, vedere [thread](thread.md). `MWAIT` e le frequenze non sono usati.

![Il menu dell'utente con la voce Sospendi e, dopo il risveglio, lo schermo bloccato](../design/prototipo/nova-os-sospensione.jpg)

*Schermate reali in QEMU, affiancate.*

## Prove

Su Linux: registri assenti, estesi o fuori dalle porte ammesse; valori mancanti, incompleti o non costanti.

Per la sospensione: valori di `_S3_`, tabella FACS assente o troppo corta, registri PCI ripristinati solo sulla stessa scheda, orologio dopo il riposo.

In QEMU, `spegnimento`: la sessione si chiude e la macchina si spegne. Alla fine Linux controlla il filesystem.

`sospensione`: tre processori con isolamento attivo e programmi al lavoro, due volte. `tools/nova-dev` controlla con QMP che la macchina sia `suspended`, attende e la risveglia.

`sospensione-scrivania`: lo stesso, chiesto dal menu dell'utente. Al risveglio lo schermo è bloccato. Dopo la password funzionano finestre, tastiera, mouse, disco, rete e audio, e il registro sul disco contiene ciò che è avvenuto. `sospensione-nvme` e `sospensione-sata` la ripetono con altri dischi. `rustyfiles` controlla il rifiuto con una chiavetta collegata.

`sospensione-ps2`: dopo il risveglio funzionano tastiera e mouse [PS/2](../drivers/input.md#tastiera-e-touchpad-ps2), il cui controller non è sul bus PCI.

## Limiti attuali

- Provato solo in QEMU. La DSDT contiene anche procedure che alcuni computer si aspettano prima dello spegnimento (`_PTS`): il kernel non le esegue, perché non interpreta quel linguaggio.
- `_S5_` si cerca nella sola DSDT, non nelle tabelle aggiuntive.
- I computer senza questi registri, che usano solo procedure del firmware, vanno spenti a mano.
- Manca il pulsante di accensione.
- Sospensione provata solo in QEMU, senza KVM. Su un computer reale il punto di ripresa è diverso, a 16 bit, e nessuno lo ha ancora eseguito.
- Dopo il risveglio, le schede di rete Realtek e i controller USB 2.0 ripartono come all'accensione, e questi ultimi sono chiesti di nuovo al firmware. Nessuna prova in QEMU li sospende.
- Non si sospende con dischi esterni collegati, con il sistema su un disco USB, con il solo schermo del firmware o senza una password.
- Il rifiuto con il sistema su USB o con lo schermo del firmware non ha una prova in QEMU.
- Nessuna sospensione automatica, né alla chiusura di un portatile. Il risveglio dipende dal firmware: pulsante, o ciò che questo permette.
- I computer che offrono solo la sospensione S0 non hanno `_S3_`: la voce non compare.
