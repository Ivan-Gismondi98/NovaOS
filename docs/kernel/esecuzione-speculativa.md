# Difese dall'esecuzione speculativa

Per essere veloci, i processori eseguono in anticipo istruzioni che poi possono annullare. L'annullamento non cancella le tracce nella cache, da cui un programma può ricostruire dati che non potrebbe leggere: la memoria del kernel (Meltdown) o quella raggiunta ingannando le previsioni del processore (Spectre). Il kernel rileva il processore, sceglie le difese e le applica a ogni passaggio. Le scelte e i motivi sono nella [decisione 0053](../decisions/0053-esecuzione-speculativa.md).

## Come si scelgono

Un processore non dichiara mai di essere vulnerabile: al massimo dichiara di non esserlo. Nel dubbio la difesa resta attiva. Un processore sconosciuto le riceve tutte, tranne quelle che richiedono un comando che non ha.

All'avvio una riga riassume le scelte del primo processore; le parole in maiuscolo indicano una difesa assente:

```text
Esecuzione speculativa: tabelle separate attive, salti protetti a ogni ingresso, previsioni scartate al cambio di programma, processori affiancati separati, cronologia innocua, buffer cancellati, registri AVX sicuri
```

`salti NON PROTETTI` e `previsioni scartate MAI` significano che il processore non offre i comandi necessari. Su un computer reale di solito basta aggiornare il firmware, che contiene il microcodice. Nella macchina virtuale predefinita di QEMU è normale.

## Difese

| Attacco | Difesa | Quando è attiva |
|---|---|---|
| Meltdown | Durante i programmi, le tabelle di pagina contengono del kernel solo ciò che serve a entrarvi | Sempre, tranne sui processori AMD e su quelli che dichiarano `RDCL_NO` |
| Spectre 2, dai programmi al kernel | Comando IBRS: dato una volta (processori recenti), a ogni ingresso (altri), oppure automatico (AMD Zen 4 e successivi) | Se il processore ha il comando |
| Spectre 2, tra programmi | Comando IBPB al cambio di programma; comando STIBP tra i due processori logici dello stesso processore fisico | Se il processore ha i comandi |
| Ritorni previsti da un altro thread | Elenco dei ritorni riempito con indirizzi innocui a ogni cambio di thread | Sempre |
| Retbleed e SRSO | IBPB a ogni ingresso nel kernel | AMD delle famiglie da 15h a 19h, se non dichiarano `SRSO_NO` |
| Branch History Injection | Cronologia dei salti ignorata nel kernel, con un comando o cancellandola a ogni ingresso | Intel con IBRS permanente, se non dichiara `BHI_NO` |
| MDS, TAA, MMIO, RFDS e TSA | Buffer del processore cancellati con `VERW` prima di tornare a un programma | Intel senza tutte le garanzie; AMD della famiglia 19h o che dichiara il comando |
| Downfall (GDS) | Istruzioni AVX vietate ai programmi | Intel con AVX2, se non dichiara `GDS_NO` o la correzione nel microcodice, tranne i modelli noti come sicuri |
| Zenbleed | Correzione attivata nel registro `DE_CFG` | AMD Zen 2, fuori da una macchina virtuale |
| Spectre 1 | Indici e indirizzi ricevuti dai programmi limitati anche durante l'esecuzione anticipata | Sempre |
| L1TF | Una voce assente nelle tabelle di pagina vale sempre zero: non indica mai memoria | Sempre |

Altre protezioni già presenti riducono il danno: SMEP, SMAP, posizione casuale dei programmi, registri vettoriali salvati e sostituiti a ogni cambio di programma.

## Tabelle separate

Il kernel gira sempre con le proprie tabelle. Quelle di un processo diventano attive solo mentre gira il suo programma. È possibile perché il kernel non usa mai gli indirizzi di un programma: ne raggiunge la memoria dalla mappa diretta, pagina per pagina.

Del kernel, nelle tabelle di un processo restano:

| Contenuto | Pagine | Permessi per il kernel |
|---|---|---|
| Codice di ingresso e uscita, sezione `.entry` | 1 | Lettura ed esecuzione |
| Tabella delle eccezioni | 1 | Lettura |
| Pagina di ingresso: segmenti, TSS, stack di ingresso, stack per gli errori gravi | 1 per processore | Lettura e scrittura |

Nessuna è accessibile al programma, ma con Meltdown sarebbe leggibile. Per questo:

- `.entry` è l'unico codice che può girare prima del cambio di tabelle, e non deve usare altra memoria;
- la pagina di ingresso non conserva registri: il codice di ingresso li copia sullo stack del thread e cancella gli originali. Restano solo indirizzi, come il punto di ritorno dell'ultimo programma e lo stack del kernel.

Dove non servono, le tabelle dei processi contengono tutto il kernel come prima, e l'ingresso segue lo stesso codice senza cambiarle.

## Ingresso e uscita

`enter_kernel`, in `kernel/nova-hal/src/x86_64/exceptions.rs`:

1. salva quattro registri sullo stack di ingresso del processore;
2. attiva le tabelle del kernel, se sono separate;
3. passa allo stack del thread e vi completa i registri;
4. applica IBRS, IBPB e cancellazione della cronologia, secondo le scelte;
5. attende con `LFENCE` che i salti precedenti siano decisi, così nessuna difesa può essere scavalcata in anticipo;
6. azzera i registri e chiama il kernel.

`return_to_user` percorre la strada inversa e cancella i buffer per ultimo, quando non deve più leggere dati del kernel.

Doppio errore, interrupt non mascherabile ed errore hardware possono arrivare in ogni istante, anche a metà di questi passaggi: usano `enter_after_fault`, che non riprende mai l'esecuzione.

## ARM64

Le regole sono le stesse, i comandi no. Il kernel legge ciò che dichiarano processore e firmware, poi usa gli stessi elenchi di Linux. La scelta è in `kernel/nova-hal/src/aarch64/speculation.rs`, l'ingresso in `exceptions.rs`.

| Attacco | Difesa | Quando è attiva |
|---|---|---|
| Meltdown | Durante i programmi, del kernel restano solo una pagina di codice e una con le radici delle tabelle | Sempre, tranne sui processori che dichiarano `CSV3` o noti come sicuri |
| Spectre 2, tra programmi e verso il kernel | Il firmware scarta le previsioni al cambio di programma | Processori senza `CSV2`, se il firmware ha la procedura |
| Spectre-BHB | Cronologia cancellata a ogni ingresso, con `CLRBHB`, una sequenza di salti o il firmware | Processori esposti secondo gli elenchi |
| Speculative Store Bypass | Spento all'avvio di ogni programma (`SSBS`), che però può riattivarlo per sé | Processori che hanno il comando |

`salti NON PROTETTI` e `cronologia NON PROTETTA` indicano che il firmware non offre la procedura: in QEMU succede con i processori più vecchi. La riga di avvio descrive il primo processore; ognuno riceve comunque le proprie difese. Le tabelle sono separate per tutti se anche uno solo è esposto.

## Regole per chi modifica il kernel

- Un indice scelto da un programma va controllato e poi passato a `nova_speculation::confine`. Se non è un indice, dopo il controllo serve `nova_speculation::barrier`.
- La memoria di un programma si raggiunge solo con `UserSpace`, che applica entrambe.
- I dati segreti non vanno nella sezione `.entry`, nella tabella delle eccezioni o nella pagina di ingresso.
- I registri vettoriali vanno sostituiti a ogni cambio di programma, mai alla prima eccezione: altrimenti si apre l'attacco LazyFP. Non vanno copiati nella pagina di ingresso.
- Una voce assente nelle tabelle di pagina deve valere zero.

## Prove

Su Linux: scelta delle difese per i principali tipi di processore, limiti degli indici, riempimento dei ritorni e cancellazione della cronologia.

In QEMU:

- `difese`: processore Intel esposto, uno Skylake. AVX deve essere vietato. Elenca le pagine del kernel in un processo e le confronta con quelle previste, controlla che i registri di un programma non vi restino, poi ripete le prove di isolamento. `difese-thread` e `difese-messaggi` ripetono quelle di thread e messaggi;
- `difese-amd`, `difese-amd-thread` e `difese-amd-messaggi`: le stesse prove con un processore AMD, senza tabelle separate ma con IBPB a ogni ingresso;
- `costo`: tempo di una chiamata e di una richiesta tra programmi. Conta solo su un processore reale.

**Che cosa non dimostrano.** L'emulazione di QEMU non esegue nulla in anticipo e ignora i registri di controllo. Con KVM, su un processore reale, si verifica anche che i registri conservino i valori scelti. In nessun caso le prove dimostrano che le difese fermino un attacco: servirebbe tentarlo su un processore esposto.

## Costo misurato

Misure del 26 dicembre 2026 con lo scenario `costo` e KVM, su un Intel Core i7-13700H, dentro WSL 2. Ogni valore è la mediana di nove misure, in tre avvii. Il processore dichiarato alla macchina virtuale determina le difese.

| Difese attive | Chiamata | Richiesta e risposta tra programmi |
|---|---|---|
| Nessuna di quelle che dipendono da comandi del processore | 636 ns | 92,6 µs |
| Quelle scelte per l'i7-13700H: IBRS permanente, cronologia cancellata, IBPB, STIBP | 712 ns | 93,8 µs |
| Le stesse, più tabelle separate | 1224 ns | 97,9 µs |
| Processore Intel esposto: tabelle separate, IBRS a ogni ingresso, buffer cancellati, IBPB, STIBP | 1834 ns | 98,0 µs |

Su questo processore le difese aggiungono circa 76 ns a una chiamata; su uno esposto, circa 1,2 µs. Per richiesta e risposta le differenze piccole rientrano nella variabilità delle misure.

I valori servono per i confronti, non come tempi assoluti: il kernel è compilato senza ottimizzazioni e la virtualizzazione è annidata. Un processore esposto è solo dichiarato, quindi su uno vero il costo può essere diverso. Manca la misura su un AMD reale, dove l'IBPB a ogni ingresso dovrebbe pesare di più.

## Limiti attuali

- **Spectre 1 non si elimina del tutto.** Sono protetti gli indici degli handle e delle regioni dei dispositivi, la scelta della chiamata e ogni copia dalla memoria dei programmi. Altri punti possono restare esposti.
- **Processori affiancati.** Due programmi sullo stesso processore fisico condividono cache e buffer: MDS e attacchi simili restano possibili tra loro. Si può evitare solo facendo girare insieme programmi dello stesso gruppo o spegnendo un processore logico su due.
- **Speculative Store Bypass** non ha difese attive: riguarda soprattutto chi esegue codice non fidato dentro il proprio processo, come un browser. Servirà una scelta per singolo programma.
- **Indirect Target Selection**, su alcuni processori Intel precedenti alla dodicesima generazione, richiede un compilatore che sposti i salti: Rust stabile non lo permette.
- **Il microcodice** viene solo dal firmware: NOVA OS non lo aggiorna.
- **I processori delle famiglie AMD 17h e precedenti** restano in parte esposti a Retbleed dal processore logico affiancato.
- Le tabelle separate svuotano le traduzioni memorizzate a ogni passaggio. I processori con gli identificativi di contesto (PCID) potrebbero conservarle, con un costo minore.
- I programmi possono leggere un contatore molto preciso, utile a questi attacchi. Toglierlo non li impedisce.

## Fonti

- Intel, [CPUID Enumeration and Architectural MSRs](https://intel.com/content/www/us/en/develop/articles/software-security-guidance/technical-documentation/cpuid-enumeration-and-architectural-msrs.html) e [Branch History Injection](https://intel.com/content/www/us/en/developer/topic-technology/software-security-guidance/technical-documentation/branch-history-injection.html)
- AMD, [Indirect Branch Control Extension](https://www.amd.com/content/dam/amd/en/documents/processor-tech-docs/white-papers/111006-architecture-guidelines-update-amd64-technology-indirect-branch-control-extension.pdf), [Software Techniques for Managing Speculation](https://www.amd.com/content/dam/amd/en/documents/resources/software-techniques-for-managing-speculation.pdf) e [Transient Scheduler Attacks](https://www.amd.com/content/dam/amd/en/documents/resources/bulletin/technical-guidance-for-mitigating-transient-scheduler-attacks.pdf)
- ARM, [Cache Speculation Side-channels](https://developer.arm.com/documentation/102816/latest/) e [Spectre-BHB](https://developer.arm.com/documentation/102898/latest/)
- Linux, [scelta delle difese per ARM64](https://github.com/torvalds/linux/blob/master/arch/arm64/kernel/proton-pack.c)
- Linux, [Gather Data Sampling](https://docs.kernel.org/admin-guide/hw-vuln/gather_data_sampling.html), [Speculative Return Stack Overflow](https://docs.kernel.org/7.2/admin-guide/hw-vuln/srso.html) e [Indirect Target Selection](https://docs.kernel.org/7.2/admin-guide/hw-vuln/indirect-target-selection.html)
