# 0361 — Un thread che aspetta il disco non ferma gli altri

- **Stato:** Da rivedere: scelta di Claude durante la correzione della scrittura lenta in Brave
- **Data:** 31 dicembre 2026
- **Approvata da:** In attesa
- **Riferimenti:** [thread dei programmi Linux](0069-thread-dei-programmi-linux.md), [Brave](0338-brave.md)

## Contesto

In Brave le lettere digitate comparivano con molto ritardo, anche di secondi, mentre nelle altre applicazioni no.

Il traduttore esegue una chiamata alla volta per ogni programma. Chi attende dati, tempo o un blocco lascia passare gli altri, ma chi chiedeva qualcosa al servizio dei file attendeva la risposta senza farlo. Brave ha decine di thread, alcuni dei quali leggono e scrivono di continuo cronologia, cookie e cache. Con il disco occupato da altro, per esempio un'installazione, ogni richiesta dura decine di millisecondi, e il thread che riceve i tasti e disegna la finestra restava quasi sempre in coda.

Si aggiungeva un difetto del filesystem: svuotare un file di 500 MB fermava il servizio dei file, e chiunque lo usasse, per dieci secondi in QEMU.

## Correzioni

La prima versione, del 31 dicembre 2026, ha avuto quattro difetti, corretti lo stesso giorno:

- la posizione poteva avanzare due volte, e un file grande scritto con più chiamate restava con un buco di zeri;
- se un thread sostituiva un file mentre un altro vi scriveva, il resto dei dati finiva nel file nuovo;
- due letture insieme con la stessa posizione potevano lasciarla oltre la fine del file;
- due aggiunte grandi insieme si mescolavano.

Avevano la stessa origine: prima il blocco proteggeva l'intera chiamata, e dopo nulla lo sostituiva mentre era libero.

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
- Come su Linux, la posizione di un file aperto appartiene a una chiamata per volta: chi vuole leggere, scrivere, spostarla o accorciare il file con lo stesso file aperto attende la fine. Ogni ripetizione ricomincia dalla posizione iniziale, quindi una chiamata interrotta a metà non la cambia mai.
- Una chiamata usa fino alla fine il file con cui è cominciata, anche se intanto un altro thread lo chiude o dà il suo numero a un altro. Se era l'ultimo riferimento lo chiude lei.
- Un'aggiunta in fondo al file (`O_APPEND`) che richiede più richieste trattiene il blocco, altrimenti quella di un altro thread potrebbe finirvi in mezzo.
- Come su Linux, un segnale non interrompe l'attesa del disco.
- `rsext4` libera insieme i blocchi vicini, con un solo controllo della mappa: vedere [`rsext4-0013`](../../third_party/README.md).

## Conseguenze

- La memoria condivisa con il servizio dei file passa da 256 a 512 KiB per ogni cartella concessa e processo.
- Se un thread cambia la cartella corrente mentre un altro sta aprendo, spostando o eliminando un file con un percorso relativo, la chiamata ripetuta può usare la cartella nuova.
- Due scritture senza `O_APPEND` nello stesso punto, con due file aperti diversi e oltre 128 KiB, possono mescolarsi. Lo stesso vale per un file accorciato con un altro file aperto durante una scrittura.
- Il servizio dei file fa ancora un lavoro alla volta. Un thread che chiede un file attende quindi chi è arrivato prima, ma non trattiene gli altri.

## Verifica

- Scenario `linux-thread`: mentre un thread scrive 1 MB con una sola chiamata, un altro ne esegue più di mille. Prima ne eseguiva una. Sei thread insieme creano, scrivono, leggono, accorciano, spostano, elencano ed eliminano file, e scrivono in uno comune senza perdere righe.
- Nello stesso scenario, un file da 2 MB scritto e riletto a pezzi, anche da una copia del file aperto e in fondo: dopo ogni chiamata la posizione è quella attesa e il contenuto non cambia.
- Sempre lì, tre casi con lo stesso file usato da due thread: il numero passa a un altro file durante una scrittura, due letture insieme, due aggiunte insieme.
- Brave in QEMU, senza KVM, mentre un altro programma scrive 500 MB alla volta sullo stesso disco. Dal tasto all'immagine sullo schermo:

| | Prima | Dopo |
|---|---:|---:|
| Mediana | 5,2 s | 0,4 s |
| Peggiore | 13,3 s | 1,1 s |
| Lettere oltre un secondo | 18 su 22 | 1 su 46 |

- Con il disco libero il ritardo è di circa 0,15 secondi, sempre in QEMU senza KVM.
- Non è ancora stato riprovato sul computer in cui il problema è comparso.
