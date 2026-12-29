# Protocollo di avvio di NOVA OS

Contratto tra chi carica il kernel e il kernel stesso, versione 4. Il codice è in `boot/nova-boot-protocol`, che fa fede per nomi e valori dei campi.

## Percorso dei dati

```text
firmware UEFI → Limine → kernel/nova-kernel/src/limine.rs → RawBootInfo → validate() → BootInfo
```

1. Limine carica il kernel e risponde alle sue richieste.
2. Il modulo `limine` copia le risposte in `RawBootInfo`, la struttura NOVA.
3. `RawBootInfo::validate` controlla la struttura e restituisce `BootInfo`, l'unica forma usata dal resto del kernel.

Il kernel accetta anche una struttura `RawBootInfo` già pronta, come quella del caricatore descritto qui sotto.

## Caricatore in prova

Il loader del sistema è Limine. NOVA OS ha anche un caricatore proprio, in Rust, che si usa solo su richiesta: `cargo nova run --nova-loader`. Il passaggio dall'uno all'altro è una decisione ancora aperta.

`boot/nova-boot-loader` è un programma UEFI. Le sue regole sono nella libreria `boot/nova-loader`, provata su Linux. Le scelte e i motivi sono nella proposta [0182](../decisions/0182-caricatore-in-rust.md).

Legge `/nova/avvio.conf` dal volume da cui è partito, una voce per riga:

| Voce | Valore |
|---|---|
| `kernel` | Percorso del kernel. È l'unica obbligatoria |
| `parametri` | [Parametri di avvio](#parametri-riconosciuti) |
| `modulo` | Nome e percorso di un modulo, separati da uno spazio. Si può ripetere fino a 16 volte |
| `schermo` | Larghezza e altezza, come `1280x800`. Se lo schermo non le ha, o senza questa voce, resta la scelta del firmware |
| `posizione` | `fissa` tiene il kernel sempre allo stesso indirizzo a ogni avvio, per il debugger |

Le righe vuote e quelle che iniziano con `#` non contano. Una voce sconosciuta o ripetuta è un errore.

Poi, nell'ordine:

1. sceglie a caso la posizione del kernel, tra 262.144 punti in 1 GiB, e quella della mappa diretta, tra 65.536 punti in 64 TiB;
2. copia il kernel, ne corregge gli indirizzi e carica i moduli;
3. crea le tabelle di pagina: ogni segmento del kernel ha solo i propri permessi e la mappa diretta non è eseguibile;
4. chiude i servizi del firmware e passa al kernel.

Tutto ciò che può fallire avviene prima del punto 4. In caso di errore il programma scrive il motivo e termina: `nova-boot-selector` può così avviare l'[altra versione](versioni-del-sistema.md) senza spegnere il computer.

Il numero casuale viene dal generatore del processore. Se manca resta solo il contatore del tempo, e la posizione è più facile da indovinare.

## Contenuto

| Dato | Obbligatorio | Condizioni principali |
|---|---|---|
| Intestazione | Sì | Firma `NOVABOOT`, versione 4, dimensione esatta |
| Mappa della memoria | Sì | Al massimo 256 aree, in ordine di indirizzo, non vuote ed entro 52 bit. RAM libera e memoria del loader sono allineate a 4 KiB e non toccano altre aree. Esiste almeno un'area libera |
| Mappa diretta | Sì | Scostamento nella metà superiore dello spazio virtuale, allineato a 4 KiB |
| Posizione del kernel | Sì | Allineata a 4 KiB e contenuta in un'area di tipo "kernel e moduli" |
| Framebuffer | No | 32 bit per pixel, colori non sovrapposti, righe abbastanza lunghe, fuori dalla memoria assegnabile |
| RSDP | No | Dentro un'area di tabelle del firmware |
| Moduli | No | Al massimo 16, allineati, separati tra loro e dal kernel; nome ASCII fino a 32 byte |
| Data di avvio | No | Secondi dal 1970, tra il 2025 e il 2500 |
| Partizione di avvio | No | Identificatore GPT della partizione da cui viene il kernel. Indica [quale versione del sistema](versioni-del-sistema.md) è in esecuzione |
| Stato di Secure Boot | No | Attivo, spento o sconosciuto. Un valore imprevisto vale sconosciuto |
| Parametri di avvio | No | Testo ASCII stampabile fino a 256 byte |

Se manca o non è valido un dato obbligatorio, il kernel scrive il motivo sulla seriale e, se può, sullo [schermo](../kernel/hal.md#messaggi-sullo-schermo), poi si ferma. Un dato facoltativo non valido viene ignorato e segnalato.

Gli indirizzi sono fisici, salvo la base virtuale del kernel. Per leggere la memoria fisica si somma lo scostamento della mappa diretta, che non copre le aree riservate o difettose.

Le informazioni sul processore non passano dal loader: il kernel le legge dal processore.

Il kernel scrive sulla seriale un riepilogo dei dati ricevuti. Della RSDP controlla anche firma e somme di verifica; le tabelle a cui rimanda sono descritte in [Interrupt e tempo](../kernel/interrupt-e-tempo.md). Sul framebuffer mostra il logo.

## Stato di Secure Boot

Limine non lo comunica. Prima di avviarlo, [`nova-boot-selector`](versioni-del-sistema.md) legge le variabili `SecureBoot` e `SetupMode` del firmware e lascia il risultato in una tabella di configurazione UEFI. Il kernel, o il caricatore di NOVA OS, la cerca tra quelle del firmware senza eseguirne il codice.

- **Attivo** e **spento** sono risposte certe del firmware. Con un BIOS tradizionale è sempre spento.
- **Sconosciuto**: il computer è partito senza `nova-boot-selector`, come nelle immagini di prova con il solo Limine, oppure le variabili non sono valide.

Il kernel scrive lo stato sulla seriale, e [RustySecurity](../apps/rustysecurity.md) lo mostra. Nessun'altra scelta ne dipende. I motivi sono nella [decisione 0298](../decisions/0298-stato-di-secure-boot.md).

## Stato della macchina all'ingresso

Su x86-64:

- modalità a 64 bit, interrupt disabilitati, un solo processore attivo, servizi di avvio del firmware conclusi;
- tabelle di pagina a quattro livelli, con il divieto di esecuzione attivo. La metà inferiore è quella del firmware;
- in `rdi` l'indirizzo di `RawBootInfo` nella mappa diretta. Con Limine vale zero, e lo stato è quello del [suo protocollo](https://github.com/Limine-Bootloader/limine-protocol/blob/trunk/PROTOCOL.md), revisione di base 6.

Su ARM64, solo con Limine e la revisione di base 6 del suo protocollo:

- livello di eccezione 1, oppure 2 con l'estensione VHE; interrupt disabilitati, un solo processore attivo, servizi di avvio del firmware conclusi;
- tabelle di pagina a quattro livelli da 4 KiB. La metà superiore è del loader, quella inferiore è libera;
- `x0` vale zero. Il kernel sceglie subito il proprio stack.

Lo spazio superiore comincia a `0xffff_0000_0000_0000` su ARM64 e a `0xffff_8000_0000_0000` su x86-64: la mappa diretta deve starci. Il resto dei dati è uguale. Il caricatore in prova funziona solo su x86-64.

Il kernel è un file ELF rilocabile, collegato negli ultimi 2 GiB dello spazio virtuale. Codice, dati costanti e dati modificabili stanno in segmenti distinti: nessuno è insieme scrivibile ed eseguibile. La base cambia a ogni avvio (KASLR).

Il kernel sostituisce le tabelle di chi lo ha caricato subito dopo aver letto i dati di avvio: vedere [Memoria del kernel](../kernel/memoria.md).

Il punto di ingresso passa subito allo stack del kernel e chiama codice Rust con la convenzione C dell'architettura, senza registri in virgola mobile.

## Parametri riconosciuti

`prova=<nome>` esegue una prova e chiude QEMU con il suo esito. I nomi sono quelli degli [scenari](../development/build-e-test.md#scenari). Le prove scrivono sulla porta usata da QEMU per chiudersi, quindi vanno usate solo lì.

`messaggi=schermo` mostra i messaggi del kernel [sullo schermo](../kernel/hal.md#messaggi-sullo-schermo), al posto del logo, finché il sistema non disegna la propria interfaccia.

`volume=<identificatore>` indica la partizione del sistema, letta dal [programma iniziale](../services/avvio-del-sistema.md). Quest'ultimo è il modulo di nome `sistema`: se manca, il kernel scrive i messaggi e resta in attesa.
