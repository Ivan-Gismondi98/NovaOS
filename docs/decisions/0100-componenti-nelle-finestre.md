# 0100 — Componenti nelle finestre

- **Stato:** Tappa approvata; dettagli scelti dall'autore, da rivedere
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano della Fase 13 (componenti disegnati dalle applicazioni) e le precisazioni dello stesso giorno: tappa 13.1
- **Riferimenti:** specifica, Fase 13; REV8; decisioni [0050](0050-finestre.md) e [0062](0062-servizio-grafico.md)

## Contesto

I componenti approvati esistevano solo nel prototipo, che riceve eventi dalle prove e scrive immagini. Le applicazioni di NOVA OS avevano finestre vere ma nessun pulsante, menu o elenco.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Libreria | `nova-ui`: l'applicazione descrive la schermata a partire dal proprio stato e riceve azioni, mai eventi grezzi | Mouse, tastiera e tocco arrivano all'applicazione nello stesso modo |
| Disegno | Nel programma, solo delle zone cambiate | Un'applicazione lenta rallenta solo sé stessa |
| Menu e domande | Livelli dentro la finestra | Non richiedono nuovi permessi né finestre fuori dai bordi |
| Tocco | Un dito alla volta. Oltre 10 punti di movimento scorre e non sceglie più nulla | Evita scelte involontarie; i gesti con più dita appartengono al sistema, tappa 13.8 |
| Guasto del servizio grafico | La libreria riapre la finestra con lo stato che il programma ha conservato | Nessuna applicazione deve occuparsene |
| Lettore schermo | Ogni componente ha ruolo, nome e stato, disponibili senza disegnare | Vedi sotto |

### Lettore schermo

La stessa descrizione da cui nasce il disegno produce un albero semantico (`View::semantics`): ruolo, nome, valore, stato, posto nell'elenco ("3 di 24"), motivo di un errore o di un'assenza. Comprende le voci fuori vista. I costruttori di ogni controllo richiedono il nome; che non sia vuoto lo devono controllare le prove dell'applicazione.

Il lettore dovrà leggere quell'albero, non lo schermo. Restano da decidere nella tappa 13.10 il canale tra applicazioni e lettore, il permesso necessario, le azioni a distanza e la libreria vocale.

## Alternative scartate

- **Componenti disegnati dal servizio grafico.** Esclusa con l'approvazione del piano: meno isolamento.
- **Albero semantico aggiunto alla fine.** Ogni applicazione già scritta andrebbe ripresa.

## Conseguenze

- Ogni programma contiene carattere, icone e disegno: quello di prova occupa circa 4,8 MB. La memoria riservata a `nova-system` sale fino a 4600 pagine, perché per avviarlo ne tiene due copie. Su un computer con poca memoria resta di 3000: riservarne di più toglierebbe spazio alle applicazioni. Dal 27 dicembre sono da 4900 a 6400: con il numero dei servizi sono cresciute anche le copie che tiene per riavviarli. Dal 29 dicembre il minimo è 5900: la scrivania ora occupa quasi 6 MB, e con meno di 1 GiB di memoria non si avviava. Anche `nova-permission-engine` dovrà crescere prima della prima applicazione installata con i componenti.
- Il tema che cambia con l'ora richiede il servizio delle preferenze, tappa 13.2: fino ad allora vale mezzogiorno.

## Verifica

Prove di `nova-ui-core` e `nova-ui-test` su Linux; scenario `componenti`. L'elenco di ciò che richiede uno schermo tattile fisico è in [Componenti](../design/componenti.md#che-cosa-dimostrano-le-prove).
