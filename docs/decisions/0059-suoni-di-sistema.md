# 0059 — Suoni di sistema

- **Stato:** Piano approvato dal responsabile del progetto, dettagli proposti
- **Data:** 26 dicembre 2026
- **Approvata da:** Il Señor, per tappe, profili e origine dei suoni
- **Riferimenti:** specifica REV18 e cap. 27.1; decisioni [0046](0046-servizio-audio.md) e [0047](0047-permessi-audio.md)

## Contesto

Il progetto ha ricevuto 40 suoni con un catalogo in CSV e JSON. Il catalogo originale indica file, nome italiano dell'evento e stato iniziale, ma non un identificatore stabile né il contenuto dei profili.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Posizione | `assets/audio/`, con la struttura ricevuta | I suoni sono dati del sistema, non di un singolo crate |
| Catalogo del sistema | `catalogo.txt`, una riga per evento | Leggibile dai programmi senza librerie esterne; il catalogo originale resta invariato e un test li confronta |
| Identificatore | Categoria ed evento, per esempio `rete.persa` | Il file può cambiare senza toccare chi segnala l'evento |
| Profili | Ogni riga indica il profilo più ridotto che attiva il suono | Ogni profilo comprende il precedente: basta un valore, e non può essere incoerente |
| Integrità | `SHA256SUMS`, controllato da `cargo nova check` | Una modifica accidentale si vede subito |
| Nome del crate | `nova-system-sounds` | `nova-sound` è già il protocollo delle schede audio |

## Alternative

- **Leggere il JSON originale:** un solo catalogo, ma serve una libreria nei programmi e mancano identificatori e profili.
- **Catalogo scritto nel codice Rust:** nessuna lettura, ma ogni modifica richiede di ricompilare il servizio.
- **Formato compresso:** meno spazio degli attuali 8,5 MB, ma richiede un decodificatore e modifica i file ricevuti.

## Conseguenze

- Il repository cresce di circa 4 MB compressi.
- Un evento nuovo richiede il file, la sua impronta e una riga nel catalogo.
- I livelli dei suoni sono molto diversi: in media da -9 a -29 dB. La correzione, senza modificare i file, si decide all'ascolto.

## Verifica

Test di `nova-system-sounds`. L'uso è descritto in [Suoni di sistema](../audio/suoni-di-sistema.md).
