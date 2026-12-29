# 0306 — Cercare un testo nella pagina

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto il 29 dicembre 2026 di colmare le lacune del browser
- **Riferimenti:** specifica, cap. 22; decisioni [0236](0236-motore-di-nova-browser.md) e [0300](0300-schede-e-impostazioni-del-browser.md)

## Contesto

Servo non sa cercare un testo in una pagina. Sa però evidenziare una selezione ed eseguire un programma nella pagina.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Comandi | Ctrl+F apre il riquadro. Invio, F3 e Ctrl+G vanno avanti, F3 e Ctrl+G con le maiuscole indietro, Esc chiude | Sono quelli degli altri browser |
| Chi cerca | Un breve programma del motore, eseguito nella pagina | Copiare tutto il testo nel browser porterebbe fuori dall'isolamento ciò che scrive un sito |
| Che cosa risponde | Soltanto due numeri: il risultato scelto e quanti sono | Il browser li controlla e non riceve testo dalla pagina |
| Come si mostra | Con la selezione, che resta dopo la chiusura | Si può copiare subito |
| Maiuscole, spazi e a capo | Non contano. Una parola divisa in più elementi della stessa riga si trova | Conta ciò che si legge |

## Conseguenze

Una pagina può falsare il numero dei propri risultati, perché il programma usa le sue funzioni. Non ottiene nulla che non abbia già.

## Limiti

- Si evidenzia un risultato alla volta.
- Non si cerca nei riquadri di altri siti, nei componenti chiusi della pagina e nei campi di testo.
- Gli accenti contano: «perche» non trova «perché».
- Servo non dice dove si trova una parola dentro a un paragrafo: se è molto alto, la posizione si stima.
- Si contano al massimo 1000 risultati, nei primi due milioni di lettere.

## Alternative

- **Modificare Servo** per cercare durante la disposizione della pagina: più preciso, ma una parte in più da aggiornare a ogni nuova versione.
