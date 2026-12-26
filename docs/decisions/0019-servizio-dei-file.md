# 0019 — Servizio dei file e permessi

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per il lavoro notturno
- **Riferimenti:** specifica, cap. 8 e 12; DO, cap. 6 (Fase 8); REV16

## Contesto

I programmi devono usare i file senza raggiungere il disco e senza vedere quelli degli altri. Serve un modello dei permessi che valga da subito, perché aggiungerlo dopo costringerebbe a cambiare ogni programma.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Permessi | **Un canale per cartella, con diritti** | Coerente con handle e messaggi: ciò che non si è ricevuto non si può nemmeno nominare |
| | Utenti e gruppi, come in Linux | Ogni programma avrebbe tutti i permessi dell'utente che lo avvia |
| | Regole centrali per percorso | Un percorso può cambiare significato tra il controllo e l'uso |
| Posizione | **Un programma isolato** | Un errore del filesystem non ferma il kernel |
| | Nel kernel | Più veloce, ma con circa 47.000 righe esterne in più tra il codice privilegiato |
| Dopo un errore del disco | **Il servizio termina** | Un nuovo avvio completa o annulla le modifiche in modo già provato |
| | Riaprire il filesystem senza terminare | I file aperti potrebbero non corrispondere più a quelli sul disco |
| Partizioni | **GPT, con codice proprio** | Formato già richiesto da UEFI; bastano 300 righe, provate con le tabelle di `sfdisk` |

## Decisione

Il servizio `nova-storage` con il protocollo `nova-file-protocol`, come descritto in [Servizio dei file](../storage/servizio-dei-file.md).

Due aggiunte servono anche ad altri programmi:

- **Memoria dinamica** (`nova_rt::heap`), con la libreria `dlmalloc`: è la stessa usata dalla libreria standard di Rust su altri sistemi.
- **Dimensione dello stack scelta da chi avvia** un programma, fino a 8 MiB. Quella predefinita resta 64 KiB e le pagine si contano tra quelle concesse.

## Conseguenze

- Le applicazioni ricevono solo le cartelle che servono. La finestra per scegliere un file potrà concederne altre.
- I diritti di un canale già concesso non si possono cambiare.
- Con 15 canali per servizio serviranno più servizi o un'attesa più ampia.
- Il protocollo ha un numero di versione e si può estendere.

## Verifica

`cargo test --package nova-file-server --package nova-file-protocol --package nova-partition` e `cargo nova run --scenario file`. La prova fallisce se `Sync` non scrive nulla o se si sbaglia l'inizio della partizione.
