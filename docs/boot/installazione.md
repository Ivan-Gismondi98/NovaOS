# Installazione

`boot/nova-install-plan` decide come usare un disco e mostra che cosa cambierà, prima di cambiarlo. Le scelte e i motivi sono nella [decisione 0078](../decisions/0078-piano-di-installazione.md).

**NOVA OS non si installa ancora:** esiste solo il piano, provato con dischi simulati. Le prove con dischi veri richiedono un'autorizzazione esplicita.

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

## Interruzioni

Quando si aggiungono partizioni si scrive prima la seconda copia della tabella, poi la prima: in ogni momento almeno una è valida e contiene tutte le partizioni esistenti. Un'installazione su tutto il disco, se si interrompe, va ripetuta: il contenuto precedente è già perso.

## Limiti attuali

- Manca chi crea i filesystem, copia il sistema e lo rende avviabile.
- Solo settori da 512 byte.
- Una tabella di un disco ingrandito dopo la creazione va prima corretta con un altro strumento.
- Il programma di scelta della versione usa la prima partizione di stato che trova: due dischi con NOVA OS nello stesso computer si confonderebbero.
