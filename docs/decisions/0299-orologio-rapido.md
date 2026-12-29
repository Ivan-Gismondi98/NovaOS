# 0299 — Orologio letto dal contatore del processore

- **Stato:** Approvata il 29 dicembre 2026 da Il Señor, dopo la prova su GhismoPC
- **Data:** 29 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** specifica, cap. 5; [interrupt, orologio e timer](0006-interrupt-e-tempo.md), [costo dei cambi di thread](../kernel/thread.md)

## Contesto

NOVA Browser è lento su GhismoPC. Durante un'animazione il kernel occupa il 61% del tempo dei processori, e circa 45 punti sono nell'orologio: metà per leggere il contatore ACPI, metà ad aspettare il blocco che lo protegge. In una macchina virtuale ogni lettura esce da essa e torna, e la libreria che disegna le pagine chiede l'ora molto spesso, da molti thread.

La decisione 0006 aveva scelto il contatore ACPI prevedendo di aggiungere quello del processore (TSC).

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Solo il contatore ACPI | Frequenza fissata dallo standard | Lento, e un solo lettore alla volta |
| Orologio di KVM (`kvmclock`) | Pronto all'uso | Vale solo in una macchina virtuale |
| HPET | Più preciso | In una macchina virtuale è lento come quello ACPI |
| **TSC misurato sul contatore ACPI, che resta di controllo** | Si legge in pochi nanosecondi e senza blocchi, anche su un computer vero | Va misurato e controllato |

## Decisione

- Il TSC si usa solo se il processore dichiara che la frequenza è fissa e che non si ferma mai (CPUID `0x80000007`, bit 8 di EDX). Altrimenti non cambia nulla.
- All'avvio l'orologio è quello ACPI. Intanto il primo processore misura il TSC per un secondo, poi l'orologio prosegue con quello, senza salti.
- La lettura non usa blocchi. L'ultima ora letta è comune a tutti i processori: nessuno ne riceve una precedente.
- All'avvio di ogni altro processore si controlla che il suo contatore stia tra due letture del primo. Se non è così, si resta con quello ACPI.
- Ogni secondo il primo processore confronta i due contatori. Con una differenza oltre il 5 per mille torna a quello ACPI e ripete la misura. Alla terza volta in poco tempo rinuncia.
- La misura si ripete su periodi sempre più lunghi, il doppio ogni volta. In WSL il contatore ACPI non è regolare: su GhismoPC, ogni mezzo minuto circa, passa da 0,7 millesimi in meno a 1,3 in più, probabilmente perché WSL corregge la propria ora. Un solo secondo di misura può quindi sbagliare di 2 minuti al giorno, un'ora di pochi secondi.
- Dopo una sospensione si resta con quello ACPI: il firmware può azzerare i contatori, anche solo su alcuni processori.
- Con `--kvm`, QEMU riceve `-cpu host,migratable=no`: altrimenti nasconde che il contatore è fisso. La macchina virtuale di prova non si sposta da un computer all'altro.

La descrizione è in [Interrupt e tempo](../kernel/interrupt-e-tempo.md).

## Conseguenze

- Il contatore ACPI resta necessario all'avvio.
- Se il TSC è in uso il primo processore si sveglia almeno una volta al secondo, invece di ogni 1,2 secondi o, con un contatore a 32 bit, ogni 5 minuti.
- I programmi continuano a chiedere l'ora al kernel. Leggerla senza chiamarlo sarebbe ancora più rapido, ma è un'altra decisione.
- Dopo una sospensione l'orologio torna lento fino al riavvio.

## Verifica

I test di `nova-time` provano misura, precisione su un anno, valori impossibili e un contatore che cambia passo. Lo scenario `tempo` ripete i controlli dopo il cambio di contatore, se il processore lo permette. QEMU senza KVM non lo permette: gli scenari sono stati provati anche dichiarando fisso il contatore nel codice, e con KVM su GhismoPC.
