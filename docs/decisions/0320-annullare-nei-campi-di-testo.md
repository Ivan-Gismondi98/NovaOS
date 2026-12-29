# 0320 — Annullare nei campi di testo

- **Stato:** Approvata, dettagli da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Responsabile del progetto, che ha chiesto di poter «tornare indietro»; le righe con * sono scelte dell'autore
- **Riferimenti:** decisione [0151](0151-selezione-e-appunti-nei-campi.md)

## Contesto

RustyFiles e la modifica del dock hanno già Annulla. In un campo di testo, invece, ciò che si cancellava o si sostituiva per errore era perso.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Tasti | Ctrl+Z annulla, Ctrl+Y o Ctrl+Maiusc+Z ripete * | Sono quelli di Windows e di Linux |
| Dove | In ogni campo, in tutte le applicazioni di NOVA OS | Se ne occupa il campo: le applicazioni non devono fare nulla |
| Che cosa torna insieme * | Una parola scritta, i caratteri cancellati di seguito, un testo incollato o tagliato | Un carattere alla volta sarebbe lento |
| Quante modifiche * | Le ultime 100, finché il campo resta aperto | La memoria usata ha un massimo |
| Password * | Non si annulla | Il campo dovrebbe conservare ciò che si è cancellato |

## Conseguenze

- In RustyFiles Ctrl+Z annulla il testo quando si scrive in un campo, e l'ultima azione sui file negli altri casi.
- Se l'applicazione riscrive il campo, come la barra degli indirizzi quando cambia pagina, si ricomincia da capo.
- Nel terminale e nei programmi per Linux non cambia nulla: lì Ctrl+Z ha già il suo significato.
- Nelle pagine di NOVA Browser decide la pagina.

## Verifica

Su Linux: parole, cancellazioni, testo incollato e tagliato, limite, password. In QEMU, scenario `componenti`: un campo corretto con Ctrl+Z e Ctrl+Y.
