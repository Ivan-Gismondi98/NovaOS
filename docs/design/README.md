# Progettazione grafica di NOVA OS

Direzione visiva, Design System e marchio di NOVA OS. **Stato: logo, temi, icone e mockup approvati il 26 dicembre 2026.** Temi e componenti sono librerie Rust e si usano nelle finestre di NOVA OS; il desktop non esiste ancora.

| Documento | Contenuto |
|---|---|
| [Design System](NOVA_DESIGN_SYSTEM.md) | Misure dei riferimenti, token, componenti, tecnologie |
| [Componenti](componenti.md) | Uso nelle applicazioni, lettore schermo, prove e limiti |
| [Temi](NOVA_THEME_SPECIFICATION.md) | NOVA Pure, NOVA Cosmic, NOVA Deep Blue |
| [Marchio](NOVA_BRAND_GUIDELINES.md) | Logo, varianti, ricostruzione in SVG |
| [Desktop Shell](NOVA_DESKTOP_SHELL.md) | Barra, dock, launcher, finestre e servizi necessari |
| [Interaction Engine](NOVA_INTERACTION_ENGINE.md) | Clic, gesti, profili, Edit Mode |
| [Gesture Manager](NOVA_GESTURE_MANAGER.md) | Il servizio che riconosce i gesti |
| [Edit Mode](NOVA_EDIT_MODE.md) | Modifica di dock, barra, launcher e Controlli rapidi direttamente sullo schermo |
| [Impostazioni di interazione](NOVA_INTERACTION_SETTINGS.md) | Che cosa ogni utente può cambiare di gesti e doppio clic |
| [Icone](NOVA_ICON_GUIDELINES.md) | Famiglie, griglia, formati |
| [Librerie grafiche](NOVA_GRAPHICS_LIBRARIES.md) | Confronto e scelta per G-07 |
| [Stato e piano](NOVA_UI_IMPLEMENTATION_STATUS.md) | Stato reale, tappe, punti da decidere |

| Cartella | Contenuto |
|---|---|
| [`references/`](references/README.md) | Le immagini approvate e l'icona di NOVA Browser |
| [`branding/`](branding/README.md) | Logo: master, esportazioni e studio iniziale |
| [`design-system/`](design-system/README.md) | Token in formato leggibile dalle macchine |
| [`icons/`](icons/README.md) | Sorgenti delle icone |
| [`wallpapers/`](wallpapers/README.md) | Sfondi originali, uno per tema |
| [`mockups/`](mockups/README.md) | Studi statici e confronto con i riferimenti |
| [`prototipo/`](prototipo/README.md) | Schermate disegnate dal codice Rust su Linux |

Le immagini definiscono la direzione artistica. In caso di conflitto su architettura, sicurezza o accessibilità prevale la [specifica REV20](../../NOVA_OS_CLAUDE_CODE_MASTER_SPECIFICATION_REV20.md).
