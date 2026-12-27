# Installazione

`boot/nova-install-plan` decide come usare un disco e mostra che cosa cambierà, prima di cambiarlo. `boot/nova-installer` esegue il piano e rende il disco avviabile. Le scelte e i motivi sono nelle decisioni [0078](../decisions/0078-piano-di-installazione.md) e [0079](../decisions/0079-installazione-su-disco.md).

Si usa dal [supporto di installazione](supporto.md). **Non esiste ancora il programma per l'utente:** tutto è stato provato solo con dischi simulati e in QEMU. Le prove con dischi veri richiedono un'autorizzazione esplicita.

## Dal disco al piano

1. Il disco si legge, senza modificarlo.
2. Il piano elenca partizioni da creare, da lasciare e da cancellare. Ogni riga dice se dei dati vanno persi.
3. L'utente conferma.
4. Il disco si rilegge: se la tabella o il primo MiB sono cambiati, ci si ferma senza scrivere.
5. Si scrive la tabella.

## Modi

| Modo | Effetto |
|---|---|
| Tutto il disco | Cancella tutto. Vale anche per un disco separato |
| Spazio libero | Usa lo spazio libero più grande. Le partizioni esistenti non si spostano e non si ridimensionano, e conservano nomi e attributi |

Il secondo modo richiede una tabella GPT integra. In entrambi le partizioni sono quelle descritte in [Versioni del sistema](versioni-del-sistema.md#disco).

| Partizione | Dimensione |
|---|---|
| EFI | 100 MiB |
| Stato | 1 MiB |
| Avvio A e B | Il doppio di loader e kernel, almeno 256 MiB ciascuna |
| Sistema A e B | Il doppio di servizi e programmi, almeno 4 GiB ciascuna |
| Dati | Tutto il resto, almeno 8 GiB |

## Dal piano al sistema

1. Si controllano firma e dimensioni dell'immagine del sistema, la stessa usata dagli [aggiornamenti](versioni-del-sistema.md#installazione). Fin qui il disco non cambia.
2. Si applica il piano e si cancella lo stato delle versioni, se ne restava uno.
3. Si scrive e si rilegge la partizione EFI.
4. Si scrive la versione nel posto A. Ogni blocco si confronta con la sua impronta e si rilegge. Il posto B resta vuoto fino al primo aggiornamento.
5. Si crea il filesystem dei dati, con le sole cartelle vuote.
6. Si scrive lo stato delle versioni: solo ora il disco si può avviare.

## Interruzioni

Finché manca lo stato, il programma di scelta non avvia nulla: un'installazione interrotta non lascia mai un sistema incompleto in uso.

Quando si aggiungono partizioni si scrive prima la seconda copia della tabella, poi la prima: in ogni momento almeno una è valida e contiene tutte le partizioni esistenti. Un'installazione su tutto il disco, se si interrompe, va ripetuta: il contenuto precedente è già perso.

## Limiti attuali

- Mancano il programma per l'utente e la scelta del disco.
- Non si installa su un disco USB, anche se il sistema può già [partire da una chiavetta](avvio-da-chiavetta.md).
- Il firmware trova NOVA OS solo dal percorso predefinito della partizione EFI: accanto a un altro sistema, su un computer vero, serve una voce di avvio.
- Il programma di scelta della versione non è firmato.
- Solo settori da 512 byte: i dischi con settori più grandi non vengono proposti.
- Una tabella di un disco ingrandito dopo la creazione va prima corretta con un altro strumento.

## Prove

Su Linux: disco vuoto, accanto a un altro sistema, sopra un'installazione precedente; immagini alterate, incomplete o troppo grandi; dischi difettosi; un'interruzione a ogni scrittura.

In QEMU, `installazione`: NOVA OS viene installato accanto a un'altra partizione, poi il firmware lo avvia da quel disco. Alla fine Linux controlla i filesystem e che l'altra partizione sia intatta.
