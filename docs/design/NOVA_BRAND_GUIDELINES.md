# Linee guida del marchio NOVA OS

**Stato: studio realizzato, logo definitivo da approvare.** La REV8 indica logo, tavolozza e caratteri come "da progettare e validare".

## 1. Analisi del riferimento

![Riferimento del logo](references/nova-logo-reference.png)

| Parte | Descrizione |
|---|---|
| Asta sinistra | Capsula verticale, dal blu in alto al ciano in basso |
| Nastro | Parte dall'asta sinistra, piega in alto, scende in diagonale e risale a destra; ciano, blu elettrico, viola, rosa |
| Asta destra | Capsula verticale, dal ciano al viola, inserita dietro al nastro |
| Orbita | Due archi assottigliati che passano dietro alla N |
| Stella | Quattro punte sull'arco superiore destro |
| Scritta | Maiuscole larghe e arrotondate; la A ha la traversa aperta a sinistra |
| Contesto | Cornice luminosa, pianeta e bagliore |

**Due N diverse.** L'icona mostra un nastro tridimensionale con orbita; le tre schermate usano una N piatta, senza orbita né piega. Non è un errore da correggere: il primo diventa il simbolo completo, la seconda quello semplificato.

Cornice, pianeta e bagliore sono scenografia: renderebbero il marchio inutilizzabile in piccolo o in un solo colore. Restano disponibili per la schermata di avvio e il materiale promozionale.

## 2. Ricostruzione in SVG

Lo studio è in [`branding/`](branding/README.md). Il contorno è stato sovrapposto al riferimento e coincide con buona approssimazione; il simbolo completo usa nove tracciati e otto sfumature lineari.

| Aspetto | Risultato |
|---|---|
| Contorno della N, orbita e stella | Ricostruibili con curve di Bézier |
| Colori | Resi con sfumature lineari; la piega interna è ancora meno netta del riferimento |
| Riflessi interni delle aste | Non ancora ricostruiti |
| Bagliore | Escluso dal master; livello separato e facoltativo |
| Scritta | Disegnata a tratti. Mancano i terminali inclinati della S; andrà convertita in contorni |
| Vettorializzazione automatica | Sconsigliata: produce molti nodi e sfumature a bande |

## 3. Varianti

| Variante | Composizione | Dimensione minima proposta |
|---|---|---|
| Completa | Simbolo completo e scritta | 160 px di larghezza |
| Simbolo | N con orbita e stella | 64 px |
| Simbolo semplificato | N piatta | 16 px |
| Orizzontale | Simbolo a sinistra della scritta | 120 px di larghezza |
| Verticale | Simbolo sopra la scritta | 96 px di larghezza |
| Monocromatica | N semplificata in un colore | 16 px |
| Per fondi scuri | Scritta `#F4F8FF` | Come la variante usata |
| Per fondi chiari | Scritta `#0B1330` | Come la variante usata |

Nella prova a dimensioni ridotte l'orbita si confonde sotto i 48 px, mentre la N semplificata resta riconoscibile a 16 px.

## 4. File da produrre

| Uso | Formato e dimensioni |
|---|---|
| Master | SVG con contorni, senza font né filtri |
| Applicazioni, dock, launcher | PNG 16, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512, 1024 |
| Avvio | Bitmap senza compressione 128 e 256, con versione monocromatica |
| Documentazione | `favicon.ico` 16/32/48, favicon SVG, PNG 180 |
| Social e repository | PNG 1280×640 |

I PNG si generano dal master con uno script ripetibile e non si modificano a mano.

## 5. Regole d'uso

- Spazio libero attorno al logo pari almeno alla larghezza di un'asta.
- Non deformare, ruotare, ricolorare o aggiungere ombre.
- Su fotografie si usa la versione monocromatica o una superficie di appoggio.
- La scritta non compare nelle icone.
- Il marchio non è prova di autenticità: servono firma e provenienza (REV5, cap. 3).

## 6. Da definire

- **Motto:** i riferimenti ne mostrano tre diversi: "Innovazione. Libertà. Insieme.", "Innovazione · Libertà · Futuro" e "Build a better tomorrow".
- **Somiglianze:** prima del rilascio pubblico serve una ricerca di anteriorità su nome e simbolo. Non è stata svolta.
- **Titolarità e registrazione:** aperte nella REV11.
