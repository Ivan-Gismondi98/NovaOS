# 0182 — Caricatore di avvio in Rust

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 10; decisioni [0003](0003-limine.md), [0004](0004-protocollo-di-avvio.md) e [0065](0065-versioni-del-sistema.md)

## Contesto

La specifica chiede di iniziare con una soluzione di avvio esistente e di realizzare NOVA Boot Manager in una fase successiva. Limine, scritto in C, era l'unica parte del sistema fuori dalla regola del solo Rust, con un'eccezione valida fino ad allora. Il kernel, le due versioni installate e l'installazione ora funzionano, e il protocollo di avvio è stabile da tempo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Caricatore | **Programma proprio in Rust, con la libreria `uefi` già in uso** | Fa solo ciò che serve a NOVA OS e segnala gli errori a chi lo avvia |
| | Continuare con Limine | Maturo, ma in C, e con un file guasto si ferma invece di lasciar provare l'altra versione |
| | Libreria `bootloader` | In Rust, ma richiede una versione instabile del compilatore |
| Dati per il kernel | **La struttura del protocollo NOVA, versione 3, già pronta** | Il kernel non deve tradurre nulla, e la controlla come prima |
| Limine | **Resta per confronto, con `--limine`** | Se un computer non parte, si capisce subito se la causa è il caricatore |
| | Toglierlo | Si perderebbe un termine di paragone prima delle prove su computer reali |

## Decisione

Come descritto in [Protocollo di avvio](../boot/protocollo-di-avvio.md#caricatore). Le immagini usano `boot/nova-boot-loader`, e nessun programma in C fa più parte del sistema avviato.

## Conseguenze

- Creare un'immagine non richiede più di scaricare il caricatore.
- È la prima parte di NOVA Boot Manager. Mancano la scelta della versione, la riparazione e la diagnostica a schermo.
- Non verifica la firma del kernel: lo farà insieme a Secure Boot, che richiede decisioni ancora aperte. Limine, com'era configurato, si comportava allo stesso modo.
- È provato solo con il firmware di QEMU. Quelli dei computer reali hanno particolarità che Limine conosce e questo programma no.
- Rifiuta l'avvio se il firmware usa tabelle di pagina a cinque livelli.

## Verifica

Test di `nova-loader` e `nova-elf`; tutti gli scenari con il nuovo caricatore; lo scenario `versione-danneggiata`, in cui un kernel troncato fa partire subito l'altra versione.
