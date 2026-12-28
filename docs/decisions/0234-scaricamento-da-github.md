# 0234 — Aggiornamenti da GitHub Releases

- **Stato:** Approvata; i dettagli dello scaricamento sono da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Il Señor ha scelto GitHub Releases e approvato il piano il 28 dicembre 2026
- **Riferimenti:** specifica, cap. 16 e questione Q-02; decisioni [0065](0065-versioni-del-sistema.md), [0119](0119-ricerca-delle-versioni.md) e [0226](0226-archivi-con-https.md)

## Contesto

Gli aggiornamenti staranno in un repository pubblico separato, gratuito e con i soli file. Ogni file di un rilascio risponde però con un rinvio a `release-assets.githubusercontent.com`, a un indirizzo di circa mille caratteri che scade in pochi minuti. NOVA OS accettava solo la risposta diretta, e uno scaricamento interrotto ricominciava da capo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Rinvii | Al massimo cinque, solo da `https` a `https` | Chi osserva una connessione non cifrata non può sceglierne la destinazione |
| Server di arrivo | Qualsiasi, con un certificato valido | GitHub può cambiarlo. A garantire il contenuto è la firma, non il server |
| Ripresa | Dal byte raggiunto, ripartendo dall'indirizzo iniziale | Quello indicato dal rinvio può essere scaduto |
| Se il server rimanda il file intero | Errore | Le due parti non si devono mescolare |
| Tentativi | Quattro, con attese crescenti. Chi legge può fermarsi tra uno e l'altro | Una rete assente non blocca il programma |
| Preparazione | `cargo nova release`, che non pubblica | Pubblicare richiede un'approvazione a parte |
| Cartella | Un solo rilascio, `stabile` | Annuncio e immagini hanno lo stesso indirizzo di partenza |

## Alternative

- **Accettare un rinvio anche da `http`.** Il contenuto resterebbe protetto dalla firma, ma chi controlla la rete potrebbe far contattare qualunque server.
- **Accettare solo i server di GitHub.** Più stretto, ma un cambiamento di GitHub fermerebbe gli aggiornamenti di tutti.
- **Conservare su disco ciò che è arrivato.** Permetterebbe di riprendere dopo un riavvio, ma serve spazio per un altro sistema completo.

## Conseguenze

- Anche RustyStore segue i rinvii e riprende gli scaricamenti.
- Finché la licenza non è scelta, il comando prepara solo versioni di prova.
- L'annuncio va rinnovato entro 90 giorni, anche senza versioni nuove.

## Verifica

Su Linux: rinvii tra server cifrati, verso server non cifrati o con un certificato scaduto, senza fine e malformati; file interrotti e ripresi, server che non riprendono o non rispondono più. In QEMU, scenario `aggiornamento-rete`: una versione interrotta a metà, ripresa e installata. **Il rinvio non è provato in QEMU, né con GitHub:** serve il repository pubblico. Il 28 dicembre si è verificato da Linux che GitHub usi TLS 1.3, un rinvio e una risposta con la lunghezza del file.
