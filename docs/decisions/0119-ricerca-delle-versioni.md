# 0119 — Ricerca delle nuove versioni del sistema

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, sezioni sugli aggiornamenti; decisioni [0064](0064-archivi-di-pacchetti.md), [0065](0065-versioni-del-sistema.md) e [0066](0066-installazione-delle-versioni.md)

## Contesto

Il servizio `aggiornamenti` installa un'immagine firmata, ma qualcuno deve sapere che esiste e procurarsela.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Dove si annuncia una versione | **In un file firmato, accanto alle immagini** | Il sistema non dipende dagli archivi delle applicazioni, che possono essere di altri |
| | Nell'indice di un archivio | Un solo formato, ma unisce due fiducie diverse |
| Chiave | **La stessa delle immagini** | Il sistema la conosce già, e chi può firmare un'immagine può già tutto |
| Vecchi annunci riproposti | **Scadenza firmata** | Chi controlla la rete non può nascondere a lungo una correzione |
| Chi scarica | **Un programma senza privilegi** | Il servizio che scrive sul disco non tocca la rete |
| Copia dell'immagine | **Nessuna: si scrive man mano nel posto libero** | Non serve spazio per un secondo sistema, e il posto resta non avviabile fino alla fine |

## Decisione

Come descritto in [Versioni del sistema](../boot/versioni-del-sistema.md#ricerca-e-scaricamento).

## Conseguenze

- L'annuncio va rinnovato prima della scadenza, anche se non ci sono versioni nuove.
- Durante uno scaricamento il computer ha una sola versione avviabile. Se la rete si interrompe riprende, vedere la [0234](0234-scaricamento-da-github.md).
- Se l'orologio del computer è molto indietro, un annuncio scaduto sembra valido.

## Server

Il 28 dicembre 2026 Il Señor ha scelto GitHub Releases, in un repository pubblico separato con i soli file. Deve essere gratuito, e il codice resta privato. Nulla si crea o si pubblica senza un'altra approvazione.

## Da decidere

Frequenza della ricerca, consenso dell'utente, nome del repository, licenza e chiave definitiva.

## Verifica

Prove di `boot/nova-system-image` e `services/nova-update-downloader`; scenario `aggiornamento-rete` in QEMU.
