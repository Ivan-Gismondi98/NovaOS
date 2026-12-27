# Linee guida delle icone NOVA

**Stato: primo insieme disegnato in [`icons/`](icons/README.md), con varianti semplificate per le dimensioni ridotte.**

## Famiglie rilevate

| Famiglia | Uso | Stile |
|---|---|---|
| Applicazioni | Dock, launcher, desktop | A colori, volumi morbidi, sfumatura dall'alto |
| Luoghi e file | File Manager, desktop | Cartelle azzurre con simbolo; documenti chiari |
| Navigazione | Barre laterali | Piccole, a colori o piene |
| Sistema | Barra superiore, comandi, stati | Monocromatiche, a tratto |

## Griglia

| Famiglia | Area | Margine | Tratto | Dimensioni |
|---|---|---|---|---|
| Applicazioni | 64 | 4 | | 24, 32, 40, 48, 64, 128, 256 |
| Luoghi e file | 64 | 4 | | 16, 24, 32, 56, 96 |
| Navigazione | 20 | 1 | 1,5 | 16, 20 |
| Sistema | 20 | 2 | 1,5 | 16, 20, 24 |

Estremità e angoli sono arrotondati. La base quadrata delle applicazioni ha raggio 15 su 64.

## Regole

- SVG come sorgente; il sistema può usare versioni convertite in fase di build.
- Le icone di sistema ereditano il colore dal token e non contengono colori fissi.
- Quelle a colori usano una tavolozza per tema, sulla stessa geometria.
- Sotto i 24 px si usa un disegno semplificato, non la riduzione automatica.
- Ogni icona ha un nome semantico, per esempio `network.wifi.connected`, e un'etichetta traducibile.
- Gli stati si distinguono anche per forma: "non disponibile" aggiunge una barra.
- Le applicazioni di terze parti non possono usare il simbolo NOVA.

## Difformità da correggere

- La stessa applicazione cambia disegno fra i temi (Store, Browser, Impostazioni): si adotta una sola geometria.
- L'icona dell'editor di testo in Pure è uguale a quella dello Store nel dock.
- La cartella del dock è gialla, quelle del File Manager sono blu. **Adottato nei disegni:** gialla per l'applicazione, blu per le cartelle.
- La bussola del browser ricorda Safari: è stata sostituita da un globo con orbita, disegno originale come chiede la specifica.

## Primo insieme

Settantasei icone: 14 applicazioni, 12 luoghi e file, 50 di sistema. Quella generica, `application`, è per le applicazioni che non ne hanno una: il dock vi scrive la prima lettera del nome. La famiglia Navigazione usa per ora i disegni di Sistema. Altri 26 disegni semplificati coprono le dimensioni ridotte: 22 di sistema fino a 18 px, 4 applicazioni fino a 28 px. Prototipo e mockup scelgono la variante in base alla dimensione effettiva in pixel. Bluetooth e Wi-Fi sono marchi di terzi: prima della distribuzione si verificano le rispettive condizioni.
