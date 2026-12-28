# 0227 — Appunti e schermo per chi scrive applicazioni

- **Stato:** Approvata per delega, da rivedere
- **Data:** 2026-12-28
- **Approvata da:** Claude, su delega di Ivan Gismondi per la notte del 27 dicembre
- **Riferimenti:** decisioni [0050](0050-finestre.md), [0151](0151-selezione-e-appunti-nei-campi.md) e [0222](0222-kit-per-le-applicazioni.md)

## Contesto

Con il kit i campi di testo copiano e incollano già da soli, ma un'applicazione non poteva avere un pulsante «Copia». Lo schermo lo leggeva solo RustyShot, parlando direttamente con il servizio grafico.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Copiare | **Un metodo di `Application`, chiesto dopo ogni evento** | Funziona come le notifiche. Passa dal canale della finestra: il servizio accetta solo se l'utente la sta usando |
| | Una funzione, da chiamare in qualunque momento | Con un altro canale il servizio la rifiuterebbe, perché quel canale non ha una finestra in uso |
| Incollare da un pulsante | **Non ancora** | Richiede il permesso `appunti`, e quasi sempre basta Ctrl+V in un campo, che non chiede nulla |
| Schermo | **Una funzione che restituisce tutti gli schermi, già in memoria** | È ciò che serve a chi elabora l'immagine, e si prova anche su Linux con immagini inventate |
| | Le righe lette una alla volta | Risparmia memoria, ma il servizio la tiene comunque occupata finché non finisce |

## Decisione

`Application::take_copied_text` e `nova_app::screen`, nella versione 0.3.0 di `nova-app`, e un modello di progetto, `schermo`.

- Regole e avvisi restano quelli del servizio grafico: il permesso `schermo` si chiede, l'avviso compare per almeno 3 secondi, e con lo schermo bloccato non si legge né si copia nulla.
- Senza permesso la risposta è `Denied`, come per il microfono.

## Conseguenze

- Nessuna modifica ai servizi e ai permessi.
- L'immagine contiene anche la finestra di chi la chiede. Chi non la vuole legge lo schermo prima di aprirla, come fa RustyShot.
- Uno schermo 4K occupa 33 MB nell'applicazione, e il doppio mentre lo si copia.

## Verifica

- Su Linux: anteprime di ogni proporzione, dimensioni errate, testo copiato una volta sola.
- Scenario `kit` in QEMU: il modello `schermo` compilato, firmato e installato con il solo kit. Senza permesso lo schermo è rifiutato. Con il permesso l'immagine arriva, e il colore copiato con il pulsante si incolla in un campo.
