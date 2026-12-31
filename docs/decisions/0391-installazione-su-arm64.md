# 0391 — Installazione, versioni e avvio protetto su ARM64

- **Stato:** Da rivedere
- **Data:** 31 dicembre 2026
- **Approvata da:** Nessuno, in attesa del responsabile del progetto
- **Riferimenti:** REV20, Fasi 15 e 18; [Versioni del sistema](../boot/versioni-del-sistema.md), [ARM64](../kernel/arm64.md), decisioni [0065](0065-versioni-del-sistema.md), [0066](0066-installazione-delle-versioni.md), [0119](0119-ricerca-delle-versioni.md) e [0280](0280-avvio-protetto.md)

## Contesto

Su ARM64 il sistema partiva solo da un disco preparato dal computer di sviluppo. Il programma di scelta, l'installazione e gli aggiornamenti esistevano solo per x86-64, e un'immagine del sistema non diceva per quale processore era: installarne una sbagliata avrebbe lasciato il computer con una versione che non parte.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Processore dell'immagine | **Nell'intestazione firmata** | Si rifiuta prima di svuotare il posto libero |
| | Solo nel nome del file | Il nome non è firmato |
| Immagini già esistenti | **Quelle senza processore valgono per x86-64** | Il formato x86-64 non cambia di un byte |
| | Una nuova versione del formato per tutti | I sistemi di prima rifiuterebbero ogni aggiornamento |
| Annuncio in rete | **Un file per processore, nella stessa cartella** | Un sistema già installato continua a leggere `versione.nova` |
| | Un solo annuncio con tutte le immagini | Le due versioni andrebbero sempre pubblicate insieme |
| Programma di scelta | **Lo stesso codice, compilato per ARM64** | Le regole dei due posti restano in un punto solo |
| | Un programma nuovo | Due programmi critici da mantenere |

## Decisione

- L'immagine per ARM64 ha un'intestazione propria. Il servizio `aggiornamenti` rifiuta quella per un altro processore, e l'utente ne legge il motivo.
- In rete ARM64 usa `versione-arm64.nova` e `sistema-1.2.3-arm64.nova`. L'annuncio contiene anche il processore, sotto la stessa firma.
- Il disco ha la stessa disposizione. Cambia solo il nome del programma avviato dal firmware, `BOOTAA64.EFI`.
- L'avvio protetto segue gli stessi passaggi, con le stesse chiavi di prova.
- `cargo nova release` e la chiavetta per i computer fisici restano solo per x86-64, finché nessun computer ARM64 è stato provato.

## Conseguenze

- Il formato può distinguere altri processori, ma ognuno richiede un'intestazione nuova.
- Limine resta il loader predefinito anche su ARM64. Il caricatore di NOVA OS esiste solo per x86-64, quindi una versione con il kernel incompleto ferma Limine, come oggi su x86-64.
- **Tutto è provato solo in QEMU**, su dischi virtuali e con chiavi di prova.
