# Dispositivi

Il kernel non contiene driver: riconosce i dispositivi PCI e ne concede l'uso a programmi isolati. Le scelte e i motivi sono nella [decisione 0012](../decisions/0012-dispositivi-e-driver.md).

**L'interfaccia è provvisoria** e provata solo con dispositivi virtuali di QEMU. Non indica compatibilità con hardware fisico.

La scelta, l'avvio e il riavvio dei driver sono descritti in [Gestore dei dispositivi e driver](../drivers/gestore-dei-dispositivi.md).

## Riconoscimento

All'avvio il kernel legge la configurazione PCI Express indicata dal firmware (tabella MCFG), attraversa i collegamenti tra bus e scrive l'elenco sulla seriale. Spegne poi l'accesso alla memoria dei dispositivi, che il firmware può aver lasciato attivo; fanno eccezione le schede grafiche.

Una regione di registri resta esclusa se non è allineata a una pagina, se divide una pagina con un altro dispositivo o se copre aree del processore.

## Uso da parte di un programma

| Chiamata | Effetto |
|---|---|
| `ReadConfiguration` | Legge la configurazione PCI, per riconoscere il dispositivo. La scrittura non è possibile |
| `OpenDevice` | Inizia l'uso esclusivo |
| `MapRegisters` | Rende accessibili i registri di una regione |
| `MapDeviceMemory` | Aggiunge memoria contigua condivisa con il dispositivo, contata tra le pagine del processo |
| `ConnectInterrupt` | Collega un interrupt del dispositivo a un evento |

L'handle di un dispositivo ha due diritti: `OPEN` per usarlo e `USE_MEMORY` per fargli raggiungere la memoria. Il secondo serve anche agli interrupt, che sono scritture in memoria.

La **tabella degli interrupt** resta riservata al kernel: chi la modifica può far scrivere il dispositivo ovunque. Le sue pagine mancano tra i registri del programma, che si interrompe se tenta di leggerle.

## Fine dell'uso

L'uso finisce quando il programma ha chiuso l'handle e non vede più registri e memoria, quindi al più tardi quando termina, anche per errore o a forza. Il kernel, in quest'ordine:

1. spegne interrupt e accesso alla memoria;
2. ripristina il dispositivo, operazione che interrompe i trasferimenti già partiti;
3. restituisce la memoria condivisa;
4. rende il dispositivo disponibile al programma successivo.

Se il dispositivo non prevede il ripristino e ha avuto accesso alla memoria, **quella memoria non viene più riutilizzata** e il dispositivo resta spento fino al riavvio.

## Dove si trova

| Parte | Compito |
|---|---|
| `kernel/nova-pci` | Configurazione, regioni, interrupt e ripristino, senza `unsafe` |
| `kernel/nova-kernel`: `device.rs` | Uso esclusivo, interrupt e rilascio |
| `kernel/nova-kernel`: `memory.rs` | Registri e memoria condivisa nei processi |
| `userland/nova-rt`: `device.rs` | Funzioni per i driver |
| `drivers/nova-virtio` | Registri e code dei dispositivi VirtIO, senza dipendere dal sistema |

Regole per chi modifica il kernel:

- Ordine dei blocchi: `DEVICES`, poi la memoria; `INTERRUPTS`, poi lo scheduler.
- Un `Control` si elimina da un thread e senza blocchi: il ripristino dura almeno 100 ms.
- Il kernel non legge né scrive registri per conto di un programma: `UserSpace::translate` li esclude.

## Compatibilità provata

| Dispositivo | Ambiente | Stato |
|---|---|---|
| Generatore di numeri casuali VirtIO 1.x (`1af4:1044`) | QEMU 8.2, macchina Q35 | Registri, interrupt, memoria condivisa e ripristino provati |

Nessun altro dispositivo è stato provato.

## Prove

Su Linux: misura delle regioni, collegamenti tra bus, elenchi che si richiudono su sé stessi, tabella degli interrupt fuori posto, ripristino, code VirtIO con risposte incoerenti.

In QEMU, scenario `dispositivi`:

- 50 richieste a un dispositivo vero e proprio, con attesa dell'interrupt;
- uso doppio, diritti mancanti e argomenti errati;
- accesso alla tabella degli interrupt;
- programma che termina, o viene fermato, con richieste in corso: il successivo trova il dispositivo ripristinato e nessuna pagina manca;
- dispositivo senza ripristino, che non viene più concesso.

Riesce anche con il kernel ottimizzato e con 1 e 8 processori. La prova fallisce se si tolgono la protezione della tabella, il ripristino, l'esclusione dei registri dalle copie del kernel o la separazione tra pagine del dispositivo e del processo.

## Limiti attuali

- **Nessun isolamento della memoria (IOMMU):** un driver con il diritto `USE_MEMORY` può far leggere e scrivere al dispositivo tutta la memoria, kernel compreso. L'isolamento del processo da solo non basta: quel diritto va dato solo a driver fidati.
- Solo interrupt MSI-X. Mancano MSI e linee tradizionali.
- Un dispositivo che invia interrupt senza sosta rallenta il sistema: non c'è ancora un freno.
- Nessun dispositivo aggiunto o rimosso a sistema acceso, nessun risparmio energetico.
- I trasferimenti in corso si considerano conclusi dopo l'attesa prevista dallo standard.
