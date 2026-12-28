# NOVA Design System

**Stato: approvato; token definiti in [JSON](design-system/README.md) e verificati. I [componenti](componenti.md) sono implementati, tranne quelli indicati tra i limiti.**

## 1. Metodo di misura

I tre riferimenti misurano 1536×864 pixel, cioè 1920×1080 con scala 125%. Un pixel dell'immagine vale quindi **1 px logico**, e tutte le misure seguenti sono in px logici.

- Posizioni e dimensioni: lette sulle immagini, con tolleranza di circa ±1 px.
- Colori: mediana di aree di 5×5 pixel.
- Opacità: stimata confrontando la variazione di colore ai due lati del bordo dei pannelli. È indicativa.

Le immagini non sono coerenti al pixel fra loro. Dove i valori divergono, il token sceglie un valore comune.

## 2. Misure rilevate

| Elemento | Pure | Cosmic | Deep Blue | Token proposto |
|---|---|---|---|---|
| Barra superiore, altezza | 40 | 48 | 37 | 40 |
| Barra del titolo | 37 | 39 | 38 | 38 |
| Finestra File Manager | 634×423 | 756×433 | 606×456 | Ridimensionabile, minimo 560×400 |
| Finestra Impostazioni | 446×375 | 594×395 | 391×369 | Ridimensionabile, minimo 440×360 |
| Barra laterale File Manager | 151 | 170 | 168 | 168 |
| Passo delle voci laterali | 29 | 28 | 29 | 30 |
| Altezza della voce selezionata | 31 | 30 | 30 | 30 |
| Passo delle voci in Impostazioni | 34 | 38 | 31 | 34 |
| Icona cartella | 60×46 | 50×44 | 48×40 | 56 |
| Passo orizzontale della griglia | 93 | 88 | 90 | 92 |
| Dock inferiore, altezza | 60 | 62 | 64 | 62 |
| Icone del dock, passo | 64 | 58 | 58 | 60 |
| Icone del dock, lato | 40 | 36 | 36 | 40 |
| Dock laterale, larghezza | assente | 98 | assente | 96 |
| Controlli Rapidi | 332×319 | 318×221 | 307×318 | Larghezza 320 |
| Launcher | 495×408 | assente | 483×431 | 488×424 |
| Cursore: traccia e pomello | 6 e 15 | 6 e 15 | 4 e 11 | 6 e 16 |

## 3. Token comuni

I valori comuni valgono per tutti i temi. I colori sono nella [specifica dei temi](NOVA_THEME_SPECIFICATION.md).

### Spaziatura

`space.1`=4, `space.2`=8, `space.3`=12, `space.4`=16, `space.5`=20, `space.6`=24, `space.8`=32. Il margine dei pannelli dal bordo dello schermo è `space.4`.

### Raggi

| Token | Valore | Uso |
|---|---|---|
| `radius.sm` | 6 | Campi piccoli, etichette |
| `radius.md` | 8 | Voci selezionate, pulsanti |
| `radius.lg` | 12 | Schede, riquadri dei Controlli Rapidi |
| `radius.xl` | 14 | Finestre e pannelli |
| `radius.dock` | 24 | Dock; 31 (a pillola) in Cosmic, 18 in Deep Blue |
| `radius.full` | metà altezza | Ricerca, pomelli |

### Tipografia

Il carattere dei riferimenti non è identificabile: le lettere sono generate e cambiano da un punto all'altro. Le proporzioni si possono invece misurare. Il rapporto fra la larghezza di "Privacy e sicurezza" e l'altezza delle maiuscole è circa 10,9.

| Candidato | Rapporto | Licenza | Osservazioni |
|---|---|---|---|
| **Noto Sans, larghezza 80-87,5%** | 10,6-11,3 | OFL 1.1 | Il più vicino per forma e proporzioni; famiglia estesa a moltissime scritture |
| Source Sans 3 | 11,8 | OFL 1.1 | Forma vicina, più largo |
| Roboto | 11,8 | OFL 1.1 | Associato ad Android |
| Inter | 12,5 | OFL 1.1 | Molto diffuso, più largo del riferimento |

**Approvato:** Noto Sans variabile a larghezza 87,5% per l'interfaccia, Noto Sans Mono per il terminale. Il carattere del logo è disegnato e non si usa per i testi.

| Token | Dimensione/interlinea | Peso | Uso |
|---|---|---|---|
| `type.caption` | 11/15 | 400 | Date, dati secondari |
| `type.body` | 13/18 | 400 | Testo ed elenchi |
| `type.label` | 13/18 | 500 | Menu, pulsanti, titoli delle finestre |
| `type.heading` | 15/20 | 600 | Titoli dei pannelli |
| `type.title` | 20/26 | 600 | Titoli di pagina |
| `type.display` | 32/38 | 600 | Data nei widget |

I riferimenti scendono a circa 10 px per i testi minori. Il minimo proposto è 11, con testo ridimensionabile fino al 200%.

### Materiali e trasparenza

| Token | Opacità stimata nei riferimenti | Valore | Sfocatura |
|---|---|---|---|
| `material.window` | 0,69-0,87 | 0,90 | 24 |
| `material.panel` | 0,62-0,77 | 0,86 (0,90 in Deep Blue) | 32 |
| `material.bar` | non misurata | 0,86 Pure, 0,90 Cosmic, 0,88 Deep Blue | 24 |
| `material.tint` | | 0,60 | 0 |
| `material.solid` | | 1 | 0 |

Le superfici sono più opache dei riferimenti. Con gli sfondi definitivi opacità più basse spostavano troppo i colori; inoltre a 0,78 dieci coppie di colori scendevano sotto la soglia di contrasto.

**La trasparenza ha tre modalità**, scelte dal responsabile del progetto il 26 dicembre 2026:

| Modalità | Effetto |
|---|---|
| **Auto**, predefinita | Accende la trasparenza se il computer la disegna abbastanza in fretta |
| **Accesa** | Sempre, anche se rallenta |
| **Spenta** | Superfici piene |

Le Impostazioni mostrano i tempi misurati sul computer in uso, con e senza trasparenza, e la differenza.

Auto applica una regola fissa: con la trasparenza, comporre uno schermo coperto da una finestra deve richiedere al massimo metà del tempo tra due immagini, cioè 8,3 ms a 60 Hz e 3,5 ms a 144 Hz. Il limite è una proposta da confermare su altri computer. La misura si ripete quando cambiano gli schermi.

Nel sistema vero dietro a una superficie si vede solo lo sfondo sfocato, mai un'altra finestra: motivi e alternative sono nella [decisione 0105](../decisions/0105-trasparenza-delle-superfici.md). Il prototipo su Linux sfoca invece tutto ciò che ha dietro.

**Non è ancora l'AI a decidere:** NOVA Intelligence arriva con la Fase 17. Allora potrà spiegare la scelta e consigliarne un'altra, mentre la regola resterà deterministica, come chiede il cap. 41.5 della specifica. La scelta manuale prevale sempre.

Oggi Auto riguarda soltanto la trasparenza. Ombre, bagliori e animazioni potranno seguire la stessa regola quando esisterà un compositore su cui misurarli.

`material.solid` è obbligatorio: sostituisce gli altri quando manca l'accelerazione grafica, quando la trasparenza è spenta e con il contrasto elevato.

### Bordi e ombre

- Bordo di 1 px con schiarimento sul lato superiore; colore definito dal tema.
- `shadow.window`: 0 12 32, opacità 0,22 in Pure e 0,45 nei temi scuri.
- `shadow.panel`: 0 8 24, opacità 0,16 e 0,38.
- Bagliore ammesso solo per logo, dock e controlli attivi. Mai dietro al testo.

### Animazioni

| Token | Durata | Uso |
|---|---|---|
| `motion.fast` | 120 ms | Passaggio del puntatore, pressione |
| `motion.base` | 200 ms | Menu, notifiche, Controlli Rapidi |
| `motion.slow` | 280 ms | Finestre, launcher, cambio di desktop o tema |

Curva di entrata `cubic-bezier(0.2, 0, 0, 1)`, di uscita `cubic-bezier(0.4, 0, 1, 1)`. Con il movimento ridotto restano solo dissolvenze fino a 120 ms; con le animazioni disattivate la durata è 0. Le immagini non mostrano il movimento, quindi questi valori sono una proposta senza riferimento.

## 4. Componenti

| Gruppo | Componenti | Stati obbligatori |
|---|---|---|
| Finestra | Cornice, titolo, comandi, ridimensionamento | Attiva, inattiva, massimizzata |
| Azioni | Pulsante primario, secondario, a icona, interruttore | Normale, puntato, premuto, focus, disabilitato |
| Input | Testo, ricerca, cursore, selezione | Come sopra, più errore |
| Navigazione | Voce laterale, schede, percorso | Come sopra, più selezionato |
| Superfici | Scheda, pannello, dialogo, menu, suggerimento | Aperto, chiuso |
| Notifiche | Avviso, voce di cronologia | Per priorità |

I controlli legati a un servizio hanno inoltre: **attivo**, **inattivo**, **in corso**, **errore**, **non disponibile**. L'ultimo spiega il motivo e non mostra mai un valore inventato.

### Pulsanti delle finestre

| Misura | Valore |
|---|---|
| Sfera | 16 px; 19 sotto al puntatore |
| Zona da premere | 28 × 38 px ciascuna, con 7 px prima della prima e dopo l'ultima |
| Colori | `color.window-button.close`, `.minimize` e `.maximize`: `top`, `bottom`, `edge`, `symbol`, uguali nei tre temi |
| Finestra non in uso | Contorno e riempimento leggero in `text-secondary` |

Stati e motivi sono nella [decisione 0270](../decisions/0270-pulsanti-delle-finestre.md).

### Scelte fatte nel codice

Sono valori di partenza: con il [NOVA Interaction Engine](NOVA_INTERACTION_ENGINE.md) l'utente potrà cambiare quelli su clic, pressioni e tasti.

- Le icone crescono della metà rispetto al testo: con il testo al 200% arrivano al 150%.
- Un controllo non disponibile riceve comunque il focus, così se ne può leggere il motivo. Al posto del valore mostra "n/d".
- Le frecce spostano il focus in menu, navigazione, griglie e dock; Tab passa da un controllo all'altro.
- Un menu si chiude premendo fuori, un dialogo solo con una scelta o con Esc.
- Un clic seleziona e il doppio clic apre; con la tastiera apre Invio. L'utente può scegliere di aprire con un clic.
- L'indicatore della pressione prolungata è un anello di 24 px accanto al nome delle operazioni, vicino al punto premuto. Nel prototipo era di 52 px attorno al puntatore, dove un dito lo copre: vedere la decisione [0207](../decisions/0207-anello-della-pressione.md).
- Un pannello modificato dall'utente può diventare più opaco del tema, mai più trasparente, e usa soltanto i colori di pannelli, finestre e barre del titolo. Il contrasto di ogni combinazione è verificato in `nova-theme`.

## 5. Accessibilità

- Contrasto minimo 4,5:1 per il testo e 3:1 per i controlli, verificato anche sul fondo più sfavorevole dietro al vetro.
- Focus visibile di 2 px con distacco di 2 px, nel colore `link` del tema.
- Area attiva minima 28×28; 40×40 con input touch.
- Nessuna informazione affidata solo al colore.
- Ogni componente nasce con ruolo, nome e stato semantici.

La richiesta colloca l'accessibilità al quattordicesimo posto, ma la specifica la vuole integrata fin dall'inizio (cap. 1.2 e REV8, cap. 8). Il piano la rende un criterio di ogni tappa; al termine resta la verifica complessiva.

## 6. Tecnologie

Verificate il 26 dicembre 2026 su crates.io e nei sorgenti pubblicati. Per renderer software e testo sono state scelte `vello_cpu` e `parley`, confermate da Il Señor il 26 dicembre 2026: prove e motivi sono nel [confronto delle librerie](NOVA_GRAPHICS_LIBRARIES.md).

| Livello | Candidato | `no_std` | Licenza | Valutazione |
|---|---|---|---|---|
| Rendering GPU | `wgpu` 31.0.1 | Crate principale sì; il resto da verificare | MIT o Apache-2.0 | Candidato della specifica. Su NOVA serve comunque un driver con API grafica, oppure un backend dedicato |
| Rendering software | `vello_cpu` 0.5.0 | Sì | Apache-2.0 o MIT | Il più promettente per qualità e velocità. Filtri limitati: assenti con più thread |
| Rendering software | `tiny-skia` 0.12.0 | Sì | BSD-3-Clause | Più semplice. Nessuna sfocatura integrata |
| Testo | `parley` 0.14.0 | Sì | Apache-2.0 o MIT | Impaginazione completa |
| Testo | `cosmic-text` 0.19.0 | Sì | MIT o Apache-2.0 | Alternativa a `parley` |
| Layout | `taffy` 0.17.0 | Sì | MIT | Flexbox e griglia |
| Accessibilità | `accesskit` 0.25.2 | Da verificare | MIT o Apache-2.0 | Modello semantico; il collegamento a NOVA va scritto |
| SVG | `resvg` 0.51.0 | Non dichiarato | Apache-2.0 o MIT | Adatto a convertire le risorse in fase di build |

`no_std` indica che il codice non richiede la libreria standard; non dimostra il funzionamento su NOVA, che va provato.

Conseguenze:

1. **Toolkit NOVA originale sopra librerie mature**, come deciso nel cap. 17. Iced e Slint restano riferimenti di studio.
2. **Prima il renderer software**: serve per QEMU, recovery e computer senza accelerazione.
3. **La sfocatura costa molto sulla CPU.** Va calcolata a risoluzione ridotta, conservata finché lo sfondo non cambia e sostituita da `material.solid` se le misure non reggono.
4. **Temi come dati**: i componenti leggono i token e non conoscono il tema attivo.
5. **Niente HTML o motore web** per la shell: contraddirebbe il toolkit nativo.

La scelta delle librerie si basa sul [confronto](NOVA_GRAPHICS_LIBRARIES.md). Il layout è scritto in `nova-ui-core` e non usa `taffy`.
