# 0356 — Le pagine già usate si riassegnano per prime

- **Stato:** Da rivedere: scelta di Claude durante la correzione dei video a scatti
- **Data:** 30 dicembre 2026
- **Approvata da:** In attesa
- **Riferimenti:** [memoria del kernel](0005-memoria.md), [memoria vicina](0186-memoria-vicina.md)

## Contesto

Su un computer Windows con WSL, durante un video in NOVA Browser, la memoria occupata da QEMU cresceva di circa 170 MB al secondo, fino ai 15 GB assegnati alla macchina virtuale. NOVA OS non la stava perdendo: la usava in giro.

Il motore del browser chiede e restituisce la memoria di un'immagine intera, circa 8 MB, a ogni pagina che disegna. L'allocatore cercava ogni pagina libera a partire dall'ultima assegnata, quindi ne prendeva sempre di nuove finché non aveva attraversato tutta la memoria. In una macchina virtuale ogni pagina mai toccata va chiesta davvero al sistema che la ospita. Su un computer fisico si usano comunque dati che la cache del processore non contiene.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Ricordare fin dove si è arrivati, e riassegnare prima di quel punto finché lì è libera più di una pagina su 16** | Nessuna memoria in più, e la ricerca resta breve |
| Ripartire sempre dall'inizio | Con molta memoria occupata si rileggerebbe ogni volta una lunga parte della mappa |
| Elenco delle ultime pagine restituite | Serve memoria per l'elenco, e una pagina restituita due volte è più difficile da riconoscere |
| Restituire la memoria libera a chi ospita la macchina | Richiede un driver apposito e serve solo nelle macchine virtuali |

## Decisione

- Ogni zona di memoria ricorda la parte già usata e quante pagine vi sono libere.
- Se sono più di una su 16 si riassegna una di quelle. Altrimenti si passa a una mai usata.
- Quando le pagine mai usate finiscono si usano tutte le altre: la memoria disponibile non cambia.

## Conseguenze

- La parte usata può superare di circa un sedicesimo il massimo realmente occupato.
- I blocchi contigui per dispositivi e pagine grandi seguono la regola di prima e partono dagli indirizzi più bassi.
- Le pagine continuano a essere azzerate prima dell'uso.

## Verifica

- Una prova di `nova-memory` prende e restituisce 300 pagine per 100 volte: ne tocca meno di 400 diverse. Con la regola precedente ne toccava 3996 su 4096.
- Su un computer Windows con WSL, con KVM e senza finestra, dopo 3 minuti dello stesso video a 480p QEMU occupa 1,6 GB invece di 15,4. Il lavoro dei processori scende da 165-169% a 138-145%. Le immagini restano 30 al secondo.
- La memoria cresce ancora di circa 25 MB al minuto. Non è stato verificato se si fermi con un video più lungo.
