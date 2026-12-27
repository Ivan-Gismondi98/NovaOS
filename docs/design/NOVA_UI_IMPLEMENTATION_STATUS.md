# Stato e piano dell'interfaccia

Aggiornato il 26 dicembre 2026.

## 1. Stato reale

| Area | Progettato | Implementato | Testato | Da realizzare |
|---|---|---|---|---|
| Riferimenti visivi | Sì | Archiviati | Conversione verificata | |
| Token e temi | Sì, file JSON | Libreria `nova-theme`, [preferenze](../services/preferenze.md) di ogni utente | 10 prove, contrasto anche dietro al vetro; scenario `preferenze` | Pagina per sceglierle |
| Logo | Sì, master SVG | Esportazioni, schermata di avvio del kernel | Esportazione ripetibile, leggibilità a 16 px, pixel riletti in QEMU | Prova su hardware reale |
| Icone | 102 disegni | Incluse nei programmi da `nova-icons` | Esame visivo, elenco confrontato con i sorgenti | Conversione in fase di build |
| Mockup | Tre temi | Solo immagini | Contenuti nei bordi a quattro formati | Pannelli secondari del launcher |
| Sfondi | Tre, originali | Generatore in Rust | Esame visivo, contrasto | Altri formati |
| Componenti | Primo insieme | Librerie `nova-ui-core` e `nova-ui`, usate in una [finestra di NOVA OS](componenti.md) | 36 prove con mouse, tastiera, tocco e semantica; scenario `componenti` | Selezione del testo, schede, selezione multipla, animazioni |
| Renderer | Sì, `vello_cpu` e `parley` | Libreria `nova-renderer`, usata dal prototipo e dal servizio grafico | 11 prove, immagini di riferimento, tempi, ridisegno parziale | Più thread, movimento fluido in 4K |
| Interazione e gesti | Sì, [progetto](NOVA_INTERACTION_ENGINE.md) | Libreria `nova-interaction` (I1), prototipo su Linux (I2) e input reale su NOVA OS (I3) | 47 prove, anche con sequenze casuali, e scenario `interazione` | Tappe I4-I6 |
| Finestre | Sì, [documento](../display/finestre.md) | Servizio grafico su NOVA OS: finestre isolate con cornici e ombre (parte di G7) | Prove su Linux e scenari `finestre`, `interazione`, `riservatezza`, `due-schermi`, `finestre-firmware` e `schermo-riserva`, con lo schermo confrontato punto per punto | Ciò che sta dietro a una superficie trasparente è solo lo sfondo, [decisione 0105](../decisions/0105-trasparenza-delle-superfici.md) |
| Shell e applicazioni | Struttura | **Solo dimostrazione su Linux** | Cartelle reali in sola lettura | Tutto, su NOVA OS |

## 2. Il vincolo principale

L'interfaccia reale dipende da processi, IPC, driver e storage: nella roadmap la grafica è la **Fase 12** e la Shell la **Fase 13**. Le finestre reali ci sono dalla Fase 12, i [cui criteri](../display/verifica-fase-12.md) sono verificati in QEMU; dock, barra e applicazioni mancano ancora. Prima della Fase 13 un "desktop NOVA funzionante" sarebbe una simulazione, che la richiesta e la specifica escludono.

Si completano però le parti indipendenti dal kernel, provate sul computer di sviluppo: marchio, token, icone, temi, componenti e disegno software.

## 3. Tappe

Le tappe hanno la sigla G per non confonderle con le Fasi della specifica. Il 26 dicembre 2026 il responsabile del progetto ha approvato G1, G2 e G3, poi ha chiesto di proseguire con le scelte consigliate: G4 e G5 sono state svolte su questa base. Lo stesso giorno ha confermato sfondi, tinte dei temi scuri e librerie grafiche; le [scelte di comportamento](NOVA_DESIGN_SYSTEM.md#scelte-fatte-nel-codice) diventano valori configurabili con la REV17.

- **G1:** completata.
- **G2:** completata, logo approvato. Le icone semplificate sono state aggiunte dopo.
- **G3:** completata, mockup approvati. Approvati anche gli sfondi definitivi.
- **G4:** completata come libreria.
- **G5:** prototipo completato su Linux; librerie approvate (G-07).
- **G6:** completata in QEMU a 1280×800. Il kernel mostra il simbolo su sfondo scuro appena controlla la memoria e la prova `dati` rilegge i pixel. L'immagine resta fissa: non indica un avanzamento, perché il kernel non ne misura uno. La memoria video si scrive ora in modalità *write-combining*; quanto basti su schermi 4K reali non è misurato.
- **G7:** completata in QEMU con le tappe 12.5-12.9. Il tema segue le preferenze dalla tappa 13.2, la trasparenza dalla 13.5. Aspetto e uso delle finestre approvati dal responsabile del progetto.
- **G8:** iniziata con la tappa 13.1, i componenti nelle finestre, e proseguita con la 13.2, le preferenze, la 13.3 e la 13.4, [barra, dock e launcher](../apps/scrivania.md), la 13.5, [Impostazioni](../apps/impostazioni.md), e la 13.6, [RustyFiles](../apps/rustyfiles.md).
- **G11:** iniziata con la tappa 13.7, [notifiche](../apps/scrivania.md#notifiche) e [Controlli rapidi](../apps/scrivania.md#controlli-rapidi). Luminosità, Bluetooth e batteria attendono i loro driver.

| Tappa | Risultato | Verifica | Prerequisito |
|---|---|---|---|
| **G1** Token e temi | Token in JSON per i tre temi | Validatore: token completi, contrasto rispettato | Approvazione |
| **G2** Marchio e icone | Logo definitivo, varianti, esportazioni, primo insieme di icone | Confronto con il riferimento, leggibilità a 16 px | Approvazione; scelta finale del logo |
| **G3** Mockup | Desktop statico nei tre temi, a 1366×768, 1920×1080 e 3840×2160 | Confronto affiancato, testo al 200% | G1, G2 |
| **G4** `nova-theme` | Crate `no_std` con token tipizzati e cambio di tema | Test unitari sul computer di sviluppo | G1; autorizzazione al codice |
| **G5** Renderer e componenti | Prototipo software con finestre, pulsanti, menu e campi | Immagini di confronto, misure, albero semantico | G4; ADR sulle librerie |
| **G6** Logo all'avvio | Simbolo sul framebuffer in QEMU | Confronto automatico di ogni pixel | Fase 2 |
| **G7** Finestre reali | Superfici isolate, compositor, focus | Arresto di un'applicazione senza effetti sulle altre | Fase 12 |
| **G8** Shell | Barra, dock, launcher | Test in QEMU nei tre temi | Fase 13 |
| **G9** File Manager | Operazioni reali su volumi di prova | Integrità, permessi, errori | Fasi 8, 9 e 13 |
| **G10** Impostazioni | Aspetto e Sistema; poi le altre sezioni con i rispettivi servizi | Persistenza per utente | Fase 13 |
| **G11** Controlli Rapidi e notifiche | Collegati ai servizi disponibili | Stati di errore e assenza del servizio | Fasi 10, 11 e 13 |
| **G12** Desktop virtuali e animazioni | Transizioni complete | Tempo dei frame, movimento ridotto | G8 |
| **G13** Verifica finale | Accessibilità, prestazioni, regressioni | Screen reader, tastiera, percentili | Tutte |

Le tappe del NOVA Interaction Engine, da I1 a I6, sono nel [suo progetto](NOVA_INTERACTION_ENGINE.md#9-tappe).

L'ordine segue quello richiesto, con due modifiche: l'accessibilità è un criterio di ogni tappa e non solo la penultima voce; i mockup anticipano il controllo di fedeltà, prima di scrivere codice.

## 4. Fedeltà ai riferimenti

1. Stessa inquadratura e stessa scala del riferimento, 1536×864 px logici.
2. Confronto affiancato e misura delle differenze di posizione: tolleranza di 2 px sugli elementi dei token.
3. Differenza di colore ΔE2000 non superiore a 3 sulle superfici, salvo le correzioni di contrasto documentate.
4. Sfondi, fotografie e dati dimostrativi esclusi dal confronto.
5. Approvazione visiva del responsabile del progetto.

### Risultato con gli sfondi definitivi

Colore misurato in otto punti per tema, sulle superfici corrispondenti, dopo il ritocco di superfici e opacità:

| Tema | Entro la soglia di 3 | Differenza massima | Punti oltre la soglia |
|---|---|---|---|
| Pure | 8 su 8 | 2,7 | Nessuno |
| Cosmic | 8 su 8 | 2,8 | Nessuno |
| Deep Blue | 8 su 8 | 2,4 | Nessuno |

Con gli sfondi definitivi e i token iniziali i punti entro la soglia erano 12 su 24. Hanno contribuito opacità più alte e colori distinti per titolo, barra laterale e pannelli. La misura vale per i mockup e per i punti scelti, non per ogni pixel. Le posizioni sono state confrontate a vista: la tolleranza di 2 px non è ancora verificata con uno strumento.

Una corrispondenza pixel per pixel non è un obiettivo: le tre immagini divergono già fra loro.

## 5. Decisioni

| ID | Questione | Scelta |
|---|---|---|
| G-01 | Avvio del piano e ammissione di codice prima della Fase 12 | Avviate G1-G3; G4-G5 svolte dopo la Fase 2, per delega |
| G-02 | Carattere dell'interfaccia | Noto Sans, larghezza 87,5% |
| G-03 | Voci della barra superiore | Applicazioni, Finestre, Aiuto |
| G-04 | Modalità chiara e scura | Un tema chiaro e uno scuro scelti dall'utente |
| G-05 | Dock e temi | Impostazione indipendente, suggerita dal tema; un solo dock alla volta |
| G-06 | Motto | Nessuno finché non viene scelto |
| G-07 | Librerie grafiche | `vello_cpu` e `parley`, approvate: [confronto](NOVA_GRAPHICS_LIBRARIES.md) |
| G-08 | Aggiornamento della specifica | [REV14](../../NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV14.md), nuovo file; la REV13 resta invariata |

Con l'approvazione del piano sono approvate le voci da G-01 a G-06. G-07, l'aspetto degli sfondi e le tinte dei temi scuri sono stati confermati il 26 dicembre 2026.

## 6. Prove su GhismoPC

Il 26 dicembre 2026, in WSL, sono riusciti i test con le immagini di riferimento e sono stati misurati i [tempi di disegno](NOVA_GRAPHICS_LIBRARIES.md#su-ghismopc).

Resta l'esame a schermo intero, su un monitor vero, di leggibilità e sfondi. Dalla cartella `graphics/`: `cargo run --release -p nova-ui-prototype -- immagini <cartella>`.

## 7. Rischi

| Rischio | Contromisura |
|---|---|
| La sfocatura è troppo lenta senza GPU | Materiale solido, sfocatura ridotta e conservata |
| Il lavoro grafico rallenta le fondamenta | Tappe G1-G3 brevi e senza codice di sistema |
| Diritti d'uso incerti sulle immagini di riferimento | Risorse ridisegnate in originale, verifica prima del rilascio |
| Un mockup viene scambiato per una funzione | Etichetta visibile e cartella separata |
| Librerie in rapida evoluzione | Versioni fissate, accesso tramite interfacce NOVA |
