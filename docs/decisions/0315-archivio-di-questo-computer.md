# 0315 — Archivio di RustyStore solo su questo computer

- **Stato:** Approvata, dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Responsabile del progetto, 29 dicembre 2026: riempire RustyStore prima solo sul proprio computer, senza pubblicare nulla. I dettagli qui sotto sono scelte di realizzazione
- **Riferimenti:** decisioni [0064](0064-archivi-di-pacchetti.md), [0225](0225-rustystore.md), [0310](0310-programmi-linux-con-vulkan.md) e [0314](0314-claude-code-nel-terminale.md)

## Contesto

RustyStore è vuoto finché nessuno pubblica un archivio. Il responsabile vuole scaricare da lì WordCraft e Claude Code. Il primo si potrà pubblicare dopo la chiave definitiva e il controllo delle licenze; il secondo non si può ridistribuire.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Contenuto | I pacchetti già preparati sul computer, letti a ogni apertura | Nessuna copia: sono collegamenti agli stessi file |
| Server | QEMU avvia `nova-dev` per ogni connessione a un indirizzo che esiste solo nella macchina virtuale | Nessuna porta aperta sul computer, nulla in rete |
| Firma | Chiavi di prova, per elenco e pacchetti | Un archivio così non si può confondere con uno vero |
| Permesso | RustyStore può chiedere anche la rete locale, solo nel disco creato da `cargo nova desktop` | L'indirizzo è nella rete simulata. Altrove il manifesto non cambia |
| Primo utente | Trova l'archivio già aggiunto | Copiare a mano una chiave di 64 cifre non insegna nulla |

## Alternative

- **Applicazioni già installate nel disco.** Più semplice, ma non si prova lo scaricamento, e il responsabile le cerca in RustyStore.
- **Un server sul computer.** Richiede una porta aperta e un programma da avviare a parte.
- **Il permesso della rete locale per tutti.** Ogni RustyStore potrebbe raggiungere i dispositivi di casa, anche senza averne bisogno.

## Conseguenze

- Il disco di `cargo nova desktop` cresce di 8 GiB, che occupa solo quando si usano.
- Chi ha già un disco lo ricrea con `--new`, che elimina utenti e file di quello precedente.

## Verifica

In QEMU, a mano: RustyStore mostra le due applicazioni, scarica Claude Code e lo installa, e il programma si apre.
