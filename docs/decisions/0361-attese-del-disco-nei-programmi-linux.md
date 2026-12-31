# 0361 — Un thread che aspetta il disco non ferma gli altri

- **Stato:** Da rivedere: scelta di Claude durante la correzione della scrittura lenta in Brave
- **Data:** 31 dicembre 2026
- **Approvata da:** In attesa
- **Riferimenti:** [thread dei programmi Linux](0069-thread-dei-programmi-linux.md), [Brave](0338-brave.md)

## Contesto

In Brave le lettere digitate comparivano con molto ritardo, anche di secondi, mentre nelle altre applicazioni no.

Il traduttore esegue una chiamata alla volta per ogni programma. Chi attende dati, tempo o un blocco lascia passare gli altri, ma chi chiedeva qualcosa al servizio dei file attendeva la risposta senza farlo. Brave ha decine di thread, alcuni dei quali leggono e scrivono di continuo cronologia, cookie e cache. Con il disco occupato da altro, per esempio un'installazione, ogni richiesta dura decine di millisecondi, e il thread che riceve i tasti e disegna la finestra restava quasi sempre in coda.

Si aggiungeva un difetto del filesystem: svuotare un file di 500 MB fermava il servizio dei file, e chiunque lo usasse, per dieci secondi in QEMU.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Lasciare il blocco durante l'attesa, ripetere la chiamata da capo e ricordare i passi già fatti** | È lo stesso metodo delle altre attese. Lo stato del programma non resta mai a metà mentre lavorano altri |
| Lasciare il blocco nel mezzo della chiamata e riprenderlo dopo | Al ritorno lo stato può essere cambiato, e in Rust chi lo stava usando ne ha ancora un riferimento esclusivo |
| Un canale con il servizio dei file per ogni thread | I file aperti appartengono al canale. Andrebbero condivisi nel servizio, che è più delicato e serve tutti |
| Un thread solo per il disco | Ogni operazione costerebbe due passaggi in più, e la chiamata andrebbe comunque divisa in due |

## Decisione

- Vale per le chiamate su file e cartelle: aprire, chiudere, leggere, scrivere, salvare, elencare, spostare, eliminare, accorciare e bloccare. Le altre che usano il disco, come `mmap`, `execve` e `fork`, attendono come prima.
- Un programma con un thread solo segue la strada di prima, che richiede un passaggio in meno.
- Per ogni cartella concessa possono essere in viaggio sei richieste, di cui due con contenuti. Il servizio risponde nello stesso ordine.
- Una lettura o scrittura che usa la posizione del file la sposta subito, e la corregge se trasferisce meno. Così due thread che scrivono nello stesso file non si sovrascrivono.
- Da quando una chiamata deve attendere, ciò che resta da eseguire non cambia più nulla. All'inizio non era così: la posizione poteva avanzare due volte, e un file grande scritto con più chiamate restava con un buco di zeri (corretto il 31 dicembre 2026).
- Come su Linux, un segnale non interrompe l'attesa del disco.
- `rsext4` libera insieme i blocchi vicini, con un solo controllo della mappa: vedere [`rsext4-0013`](../../third_party/README.md).

## Conseguenze

- La memoria condivisa con il servizio dei file passa da 256 a 512 KiB per ogni cartella concessa e processo.
- Se un programma chiude un file mentre un altro suo thread lo sta usando, può restare aperto nel servizio dei file finché il programma non finisce.
- Il servizio dei file fa ancora un lavoro alla volta. Un thread che chiede un file attende quindi chi è arrivato prima, ma non trattiene gli altri.

## Verifica

- Scenario `linux-thread`: mentre un thread scrive 1 MB con una sola chiamata, un altro ne esegue più di mille. Prima ne eseguiva una. Sei thread insieme creano, scrivono, leggono, accorciano, spostano, elencano ed eliminano file, e scrivono in uno comune senza perdere righe.
- Nello stesso scenario, un file da 2 MB scritto e riletto a pezzi, anche da una copia del file aperto e in fondo: dopo ogni chiamata la posizione è quella attesa e il contenuto non cambia.
- Brave in QEMU, senza KVM, mentre un altro programma scrive 500 MB alla volta sullo stesso disco. Dal tasto all'immagine sullo schermo:

| | Prima | Dopo |
|---|---:|---:|
| Mediana | 5,2 s | 0,4 s |
| Peggiore | 13,3 s | 1,1 s |
| Lettere oltre un secondo | 18 su 22 | 1 su 46 |

- Con il disco libero il ritardo è di circa 0,15 secondi, sempre in QEMU senza KVM.
- Non è ancora stato riprovato sul computer in cui il problema è comparso.
