# 0186 — Memoria vicina al processore

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 7; decisioni [0005](0005-memoria.md), [0128](0128-memoria-al-primo-uso.md) e [0180](0180-topologia-dei-processori.md)

## Contesto

Nei computer con più CPU ogni CPU ha la propria memoria: leggere quella di un'altra è più lento. Lo scheduler tiene già un thread nello stesso nodo quando può, ma la memoria veniva presa dalla prima pagina libera, ovunque fosse.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Fonte | **Tabella ACPI SRAT** | È la stessa usata per i processori |
| Da quale nodo | **Quello del processore che chiede la pagina** | Le pagine dei programmi si assegnano al primo uso, quindi di solito è chi le userà |
| | Nodo scelto dal programma | Serve una chiamata nuova; si può aggiungere in seguito |
| | Pagine distribuite tra tutti i nodi | Tempi uniformi, ma mai i migliori |
| Nodo pieno | **La zona con più pagine libere** | Nessuna richiesta fallisce se resta memoria |
| | Il nodo meno distante, secondo la tabella SLIT | Conta solo con più di due CPU |
| Struttura | **Una sola mappa divisa in zone** | Controlli, conteggi e pagine in comune restano gli stessi |
| | Un allocatore per nodo | Più codice, senza vantaggi finché il blocco della memoria è unico |

## Decisione

Come descritto in [Memoria del kernel](../kernel/memoria.md#memoria-vicina).

## Conseguenze

- Con un solo nodo, cioè in quasi tutti i computer da scrivania, le pagine si scelgono come prima.
- Un thread spostato su un altro nodo continua a usare la memoria lontana.
- Un confine tra nodi che non cade su un multiplo di 256 KiB si sposta all'indirizzo multiplo precedente: poche pagine possono risultare del nodo sbagliato, senza altri effetti.
- La memoria presa prima di leggere la tabella, cioè quella del kernel all'avvio, resta dove si trova.

## Verifica

Prove su Linux per tabella, zone, nodi pieni e aree troppo numerose. Scenario `topologia` in QEMU, con due nodi da 128 MB. QEMU non simula la differenza di velocità: il guadagno non è mai stato misurato.
