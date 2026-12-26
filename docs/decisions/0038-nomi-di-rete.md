# 0038 — Traduzione dei nomi e numeri imprevedibili

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 13; decisioni [0034](0034-protocolli-di-rete.md), [0035](0035-collocazione-della-rete.md) e [0037](0037-rete-nella-libreria-standard.md)

## Contesto

I programmi indicano i computer per nome. Il protocollo DNS non è cifrato: una risposta falsa si riconosce solo perché chi la invia non conosce il numero e la porta della domanda. `smoltcp` li sceglieva con una formula prevedibile, la stessa dei numeri iniziali TCP, che chiunque può osservare.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Numeri di `smoltcp` | **Copia corretta in `third_party`, con ChaCha20** | Protegge insieme DNS, connessioni e DHCP; usa una libreria già presente |
| | Solo un DNS scritto da noi | Lascerebbe prevedibili le connessioni |
| | Cambiare il valore iniziale a ogni uso | `smoltcp` non lo permette dall'esterno |
| Chi traduce i nomi | **Il servizio di rete, per tutti** | Un'applicazione non deve conoscere la configurazione della rete; un solo programma interpreta le risposte |
| Attesa della risposta | **Un canale per ogni domanda** | Il servizio non si ferma e il programma può porre più domande insieme |
| `localhost` | **Risolto da `std`, senza chiedere alla rete** | RFC 6761: non deve uscire dal computer |
| Prove | **Rete simulata in Rust, `network/nova-net-simulator`** | QEMU isolato dalla rete non offre i nomi; la stessa rete serve alle prove su Linux e in QEMU |

Lo scenario `rete` usa ancora la rete simulata da QEMU: è scritta da altri, e le due parti non possono condividere lo stesso errore.

## Decisione

Come descritto in [Servizio di rete](../network/servizio-di-rete.md) e [Protocolli di rete](../network/protocolli.md).

## Conseguenze

- A ogni aggiornamento di `smoltcp` va riportata la correzione. Si potrebbe proporla agli autori: lo decide il responsabile del progetto.
- Chi si trova sul percorso dei dati può comunque leggere e falsificare le risposte. Servono DNS cifrato o DNSSEC, ancora da decidere.

## Verifica

- `cargo test -p nova-net-stack`: nomi, errori, risposte alterate, numeri diversi con semi diversi.
- `cargo nova run --scenario permessi`: nomi tradotti con `std::net`.
