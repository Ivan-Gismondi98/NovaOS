# 0209 — Pagina delle copie di sicurezza

- **Stato:** Proposta dall'autore, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare. La durata di 90 giorni delle copie è già approvata
- **Riferimenti:** specifica, cap. 22.8; decisioni [0077](0077-copie-di-sicurezza.md), [0115](0115-copie-automatiche.md) e [0106](0106-rustyfiles.md)

## Contesto

Le copie automatiche funzionano, ma nessuno poteva attivarle: mancava dove scegliere il disco, leggere la chiave di recupero e ripristinare i documenti.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Una pagina delle Impostazioni, "Copie di sicurezza" | È una scelta di ogni utente, come le altre. Nessun programma in più |
| Chi lavora | Il programma delle copie, che esiste già. Le Impostazioni gli inviano solo richieste | Le Impostazioni non vedono dischi, chiavi e file |
| Scelta del disco | "Usa questo disco", e la prima copia parte subito | Non resta il dubbio che funzioni |
| Contenuto del disco | Non si elimina nulla: le copie stanno in una cartella a parte | Nessuna conferma da leggere, perché nulla va perso |
| Chiave di recupero | Si vede una volta, finché l'utente non preme "L'ho scritta" o esce | Conservarla nel computer toglierebbe valore alle copie cifrate |
| Copie di un altro computer | "Riapri le copie", con la chiave di recupero | Serve proprio quando il computer di prima non c'è più |
| Ripristino | Tutti i documenti di una copia, in una cartella nuova: `Documenti/Ripristinati/Copia del …` | I documenti di adesso non cambiano. Quello che serve si prende con RustyFiles |
| Chi scrive tra i documenti | Il programma delle copie scrive in una cartella a parte; il gestore delle applicazioni la sposta tra i documenti quando è completa | Chi fa le copie continua a non poter modificare i file da proteggere, e un ripristino interrotto non si vede |
| Dischi non adatti | La pagina dice che servono dischi ext4 e che si preparano da RustyFiles | Motivi nella decisione 0115 |

## Alternative

- **Un'applicazione a parte.** Un'altra finestra per poche scelte. Si può sempre aggiungere.
- **Ripristinare al posto dei documenti attuali.** Più diretto, ma un clic sbagliato cancellerebbe il lavoro recente.
- **Scegliere singoli file da ripristinare.** Utile, ma richiede di sfogliare l'archivio cifrato. Si può aggiungere senza cambiare il resto.

## Conseguenze

- Finché nessuno apre la pagina, i dischi di chi non ha scelto le copie non si toccano.
- Il ripristino occupa lo spazio di un'altra copia dei documenti.
- Chi perde sia la password sia la chiave di recupero perde le copie.

## Verifica

Su Linux: ogni richiesta e risposta del canale, stati e messaggi della pagina, nomi già usati. In QEMU, scenario `impostazioni-copie`: un utente sceglie il disco, legge la chiave, fa due copie e ne ripristina una; un altro trova le copie del primo e sbaglia la chiave. Poi Linux confronta i documenti ripristinati con gli originali.
