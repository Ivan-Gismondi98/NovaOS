# 0182 — Caricatore di avvio in Rust

- **Stato:** Proposta. Limine resta il loader del sistema, come stabilito dalla [0003](0003-limine.md)
- **Data:** 27 dicembre 2026
- **Proposta da:** Claude
- **Riferimenti:** specifica, cap. 10; decisioni [0003](0003-limine.md), [0004](0004-protocollo-di-avvio.md) e [0065](0065-versioni-del-sistema.md)

## Contesto

La specifica chiede di iniziare con una soluzione di avvio esistente e di realizzare NOVA Boot Manager in una fase successiva. Limine, scritto in C, è l'eccezione temporanea alla regola del solo Rust. Questo programma permette di valutare un'alternativa senza cambiare il loader in uso.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Caricatore | **Programma proprio in Rust, con la libreria `uefi` già in uso** | Fa solo ciò che serve a NOVA OS e segnala gli errori a chi lo avvia |
| | Continuare con Limine | Maturo e già approvato, ma in C, e con un file guasto si ferma invece di lasciar provare l'altra versione |
| | Libreria `bootloader` | In Rust, ma richiede una versione instabile del compilatore |
| Dati per il kernel | **La struttura del protocollo NOVA, versione 3, già pronta** | Il kernel non deve tradurre nulla, e la controlla come prima |
| Uso | **Solo su richiesta, con `--nova-loader`** | Limine resta quello di tutte le immagini finché il responsabile del progetto non decide diversamente |

## Proposta

Come descritto in [Protocollo di avvio](../boot/protocollo-di-avvio.md#caricatore-in-prova). Per adottarlo al posto di Limine serve un'approvazione esplicita, che modificherebbe la decisione 0003.

## Conseguenze

- Il kernel riconosce chi lo ha avviato: accetta una struttura già pronta oppure traduce le risposte di Limine.
- È una prima parte di NOVA Boot Manager. Mancano la scelta della versione, la riparazione e la diagnostica a schermo.
- Non verifica la firma del kernel: riguarda Secure Boot, che richiede decisioni ancora aperte. Limine, com'è configurato, si comporta allo stesso modo.
- È provato solo con il firmware di QEMU. Quelli dei computer reali hanno particolarità che Limine conosce e questo programma no.
- Rifiuta l'avvio se il firmware usa tabelle di pagina a cinque livelli.

## Verifica

Test di `nova-loader` e `nova-elf`; scenari ripetuti con `--nova-loader`; lo scenario `versione-danneggiata`, che usa sempre questo programma e in cui un kernel troncato fa partire subito l'altra versione.
