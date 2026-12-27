# 0176 — RustyShot, immagini dello schermo

- **Stato:** Presa dall'autore durante la delega del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, cap. 17; decisioni [0076](0076-riservatezza-e-guasti-delle-finestre.md) e [0106](0106-rustyfiles.md)

## Contesto

Il servizio grafico sa già consegnare un'immagine dello schermo a chi ne ha il permesso, ma nessun programma del sistema la usava: non si poteva conservare ciò che si vede.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Chi legge e salva | Un'applicazione a parte, RustyShot | La scrivania resta senza il diritto di leggere lo schermo |
| Come si apre | Stamp, o dal launcher. Stamp si può cambiare come le altre scorciatoie | È il tasto che tutti provano per primo |
| Che cosa si vede | Lo schermo com'era alla pressione, menu aperti compresi | RustyShot legge lo schermo prima di mostrare la propria finestra |
| Quando si salva | Solo con "Salva". "Scarta" non lascia nulla | Uno schermo può contenere dati riservati |
| Dove | `Documenti/Immagini`, con il nome `Schermo 1.png`, `Schermo 2.png` e così via | Un'immagine esistente non viene mai sostituita |
| Che cosa raggiunge | La sola cartella `Immagini` e il servizio grafico | Non le servono gli altri documenti né la rete |
| Permesso | Lo concede il gestore, senza domanda, perché solo l'utente può avviarla dalla scrivania | Premere Stamp è già la risposta. L'avviso "sta leggendo lo schermo" resta |
| Formato | PNG, con la libreria `png` che RustyFiles usa già | Senza perdite, nessuna dipendenza nuova |
| Più schermi | Un'immagine per ognuno, tra cui scegliere | L'utente non deve prepararsi prima |

Il nome è **provvisorio**: una ricerca del 27 dicembre non ha trovato programmi omonimi, ma manca una verifica dei marchi.

## Alternative

- **Salvataggio immediato, senza finestra.** Più rapido, ma riempie i documenti e conserva anche ciò che non si voleva.
- **Lettura fatta dalla scrivania.** Darebbe a un programma sempre aperto il diritto di leggere tutto lo schermo.

## Conseguenze

- A schermo bloccato il servizio grafico rifiuta la lettura, come a ogni programma.
- Tra la pressione e la lettura passa il tempo di avvio del programma: un'immagine in movimento può essere già cambiata, e il dock può indicare che RustyShot è aperto.
- Ogni pressione apre una finestra. Se ne resta aperta una, compare nell'immagine successiva.

## Verifica

Su Linux: pixel del file, nomi, spazio, più schermi, testo ingrandito. In QEMU, scenario `schermata`: l'immagine riletta dal disco coincide con lo schermo, menu compreso, e ciò che si scarta non c'è.
