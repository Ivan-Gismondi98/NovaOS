# 0286 — Sospensione in memoria

- **Stato:** Da rivedere: scelta con la delega notturna del 29 dicembre 2026
- **Data:** 29 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, cap. 7.3 e 41.5; [spegnimento](0083-spegnimento.md), [gestore dei dispositivi](0013-gestore-dei-dispositivi.md), [accesso e blocco](0134-accesso-e-blocco.md), [servizi ritrovati](0228-servizi-ritrovati.md)

## Contesto

Con la sospensione ACPI S3 resta accesa solo la memoria. Processori, interrupt, isolamento dei dispositivi e dispositivi perdono ogni impostazione. Al risveglio il firmware riaccende il primo processore e salta a un indirizzo scelto dal sistema.

I driver di NOVA OS sono programmi separati, che il gestore sa già fermare e riavviare. I programmi aperti non devono accorgersi di nulla.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Ogni driver salva e ripristina il proprio dispositivo | Ripresa più veloce | Un secondo percorso per ogni driver, da provare quanto il primo |
| **I driver terminano prima e ripartono dopo** | Usa il percorso già provato dopo un guasto | La ripresa dura quanto un avvio dei dispositivi |
| Il kernel si sospende anche con dispositivi in uso | Nessuna collaborazione richiesta | Scritture perse a metà |
| Sospensione S0 (`s2idle`) | Unica su molti portatili recenti | Richiede un interprete AML e il risparmio di ogni dispositivo |

## Decisione

- **Il kernel sospende solo se nessuno usa un dispositivo**, altrimenti risponde `Busy` senza conseguenze. La chiamata `Suspend` richiede lo stesso diritto di `SetProfile`, che ha solo il programma iniziale.
- **Prima si bloccano le finestre, poi si fermano i driver.** Lo schermo resta bloccato anche se la sospensione non riesce. Chi non ha una password, come l'ospite, non può sospendere: non potrebbe sbloccare.
- **I dischi interni conservano i client.** Il driver rende permanenti i dati, lascia al gestore i canali con la memoria e la parte di disco di ognuno, e termina. Il driver nuovo li riprende: chi legge un file attende, senza errori. Sono NVMe, VirtIO e SATA.
- **Gli altri driver chiudono i canali**, come dopo un guasto. Schermo, input, rete e audio li chiedono di nuovo.
- **Con un disco esterno collegato non si sospende**: sarebbe come toglierlo senza espellerlo. Un avviso lo spiega. Lo stesso vale se il sistema è su un disco USB.
- **Con il solo schermo del firmware non si sospende**: nessuno lo riaccenderebbe. Serve una scheda grafica con un driver proprio.
- **Punto di ripresa.** Su un computer reale è quello a 16 bit, il più usato e provato dai firmware. In una macchina virtuale è quello a 32 bit, previsto dallo stesso standard: QEMU 8.2 senza KVM non esegue il passaggio di OVMF a 16 bit.
- La voce **Sospendi** è nel menu dell'utente e nella ricerca, solo se il computer lo permette. Non c'è una sospensione automatica.

## Conseguenze

- Oggi l'unico schermo con un driver proprio è quello VirtIO: la voce compare quindi solo nelle macchine virtuali. Il percorso a 16 bit per i computer reali è scritto ma non provato.
- Il kernel non esegue le procedure `_PTS` e `_WAK` del firmware, come per lo spegnimento.
- Le connessioni di rete aperte possono cadere, come dopo aver staccato il cavo.
- NVMe e VirtIO non controllano il numero di serie: un disco sostituito durante il riposo con uno di dimensioni uguali non verrebbe riconosciuto. SATA lo controlla.
- Il rifiuto con il sistema su USB e con il solo schermo del firmware è scritto ma non ha una prova in QEMU.
- È reversibile: senza la voce del menu il resto del sistema si comporta come prima.

## Verifica

- `sospensione`: il kernel con tre processori e isolamento attivo si sospende due volte. QEMU conferma lo stato `suspended`. Programmi, processori, data, orologio e driver riprendono; con un dispositivo in uso la richiesta viene rifiutata.
- `sospensione-scrivania`: l'utente sceglie Sospendi due volte. Al risveglio lo schermo è bloccato; dopo la password tornano finestre, tastiera, mouse, disco e rete, e il registro sul disco contiene le operazioni nell'ordine giusto.
- `sospensione-nvme` e `sospensione-sata`: lo stesso, con il sistema su un disco di quel tipo.
- `rustyfiles`: con una chiavetta collegata la richiesta viene rifiutata e un avviso lo spiega.
- `servizi`: un programma senza il diritto non può né sospendere né sapere se si può.
