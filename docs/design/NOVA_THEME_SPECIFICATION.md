# Specifica dei temi NOVA

**Stato: direzione approvata, token definiti e verificati; cambio di tema implementato come libreria in `graphics/nova-theme`, non ancora collegato al sistema.** Tre temi, un solo Design System: cambiano i valori, non i componenti né il comportamento.

## 1. Struttura

```text
Primitivi  →  Semantici        →  Componente
blu.600       color.accent        button.primary.background
```

1. **Primitivi:** la tavolozza. Le applicazioni non li usano mai direttamente.
2. **Semantici:** i ruoli elencati sotto. Ogni tema deve definirli tutti, altrimenti la verifica fallisce.
3. **Componente:** solo dove un componente si discosta dal ruolo comune.

Sopra al tema agiscono, nell'ordine: accento scelto dall'utente, contrasto elevato, trasparenza, movimento ridotto. Le impostazioni di accessibilità prevalgono sempre.

## 2. Colori

I valori sono nei file di [`design-system/`](design-system/README.md), che prevalgono su questa tabella.

Fra parentesi il valore misurato, quando differisce. Gli scostamenti servono al contrasto o a uniformare le aree.

| Token | Pure | Cosmic | Deep Blue |
|---|---|---|---|
| `color.bar` | `#C9D9FB` (`#C9DAFD`) | `#000B1A` (`#020B1D`) | `#062453` (`#042352`) |
| `color.surface` | `#EAEDFD` (`#E1E4F6`, `#E7E7F5`) | `#091226` (`#0B1327`) | `#071B37` (`#0B1B38`, `#132246`) |
| `color.titlebar` | `#EAEDFD` | `#2A2338` | `#103061` |
| `color.sidebar` | `#EAEDFD` | `#010A19` | `#0C1F3B` |
| `color.panel` | `#EAEDFD` | `#04101F` | `#020F28` |
| `color.surface.raised` | `#F1F2FA` (`#EEEFF8`) | `#171F38` (`#171A30`, `#18223C`) | `#15264A` (`#19223F`, `#13243E`) |
| `color.field` | `#EEEFF8` | `#151E33` | `#10264A` |
| `color.selection` | `#B7D3FD` (`#B2CFFC`, `#BAD5FE`) | `#0B2F77` | `#0C3F7E` (`#0C3973`, `#093D7B`) |
| `color.text` | `#0B1330` (`#050B1F`) | `#F3F7FF` | `#EDF2FF` |
| `color.text.secondary` | `#44506B` (`#4B5166`) | `#ABB4CC` (`#ABAEC4`) | `#A9B7D3` (`#9CAAC5`) |
| `color.link` | `#0B4BC0` (`#2551B2`) | `#5CA8FF` (`#5E94CF`) | `#58B4FF` |
| `color.accent` | `#1E6BFA` (`#2772FA`) | `#0F6FEA` (`#1283F6`) | `#0F6FEA` (`#1170EB`) |
| `color.accent.on` | `#FFFFFF` | `#FFFFFF` | `#FFFFFF` |
| `color.accent.alt` | `#7A35F5` | `#8F4BE7` | `#17A9FA` |
| `color.control.border` | `#5A6588` | `#6C7CA3` | `#7A8FB8` |
| `color.border` | `#F9F8FF` | `#5F698E` | `#567AB2` |
| `color.success` | `#055A2A` (`#2C6D4A`) | `#2FD08A` (`#55C19A`) | `#35D39A` (`#51CBA7`) |
| `color.warning` | `#744300` | `#FFC45C` | `#FFC45C` |
| `color.danger` | `#A01828` | `#FF7A85` | `#FF8D96` |

`titlebar` e `sidebar` sono velature al 60% sopra il corpo della finestra: il colore che si vede è una mescolanza dei due. `panel` vale per pannelli, menu e dock. In Pure coincidono con `surface`.

`warning` e `danger` non compaiono nei riferimenti: sono valori scelti per NOVA. Successo, avviso, errore e bordi dei controlli sono stati corretti dopo la verifica automatica del contrasto.

### Contrasto

Calcolato con la formula WCAG 2. "Peggiore" indica la superficie con un campione di sfondo sfavorevole dietro al vetro (`#1B2B4A`, `#E08BD0`, `#C9D8F0`).

| Coppia | Pure | Cosmic | Deep Blue | Soglia |
|---|---|---|---|---|
| Testo, normale / peggiore | 15,7 / 12,1 | 17,4 / 14,4 | 15,4 / 11,9 | 4,5 |
| Testo secondario | 6,9 / 5,3 | 9,0 / 7,5 | 8,5 / 6,6 | 4,5 |
| Collegamento e focus | 6,5 / 5,0 | 7,5 / 6,3 | 7,7 / 5,9 | 4,5 |
| Successo | 7,2 / 5,6 | 9,3 / 7,8 | 9,0 / 6,9 | 4,5 |
| Avviso | 7,1 / 5,5 | 11,8 / 9,8 | 10,9 / 8,4 | 4,5 |
| Errore | 6,8 / 5,2 | 7,4 / 6,2 | 7,8 / 6,0 | 4,5 |
| Bordo dei controlli | 4,9 / 3,8 | 4,5 / 3,7 | 5,3 / 4,1 | 3 |
| Bianco su accento | 4,6 | 4,7 | 4,7 | 4,5 |
| Testo su selezione | 12,0 | 11,6 | 9,2 | 4,5 |

In Deep Blue il riempimento con l'accento si stacca poco dal pannello nel caso peggiore (2,8:1). I controlli pieni hanno quindi anche il bordo `color.control.border`.

## 3. Carattere dei temi

| | Pure | Cosmic | Deep Blue |
|---|---|---|---|
| Modalità | Chiara | Scura | Scura |
| Superfici | Bianco azzurrato, vetro chiaro | Blu quasi nero, vetro scuro | Blu profondo, vetro bluastro |
| Accento | Blu, sfumatura verso il viola | Azzurro elettrico e viola | Blu e ciano |
| Bagliore | Nessuno | Controllato: dock, logo, cursori | Leggero: logo, icone |
| Dock proposto | Inferiore | Laterale | Inferiore |
| Indicatore di applicazione aperta | Punto (non visibile nel riferimento) | Linea luminosa | Punto |
| Riquadri dei Controlli Rapidi | Rettangolo con etichetta esterna | Cerchio con etichetta esterna | Riquadro con etichetta interna |
| Cartelle | Azzurro verso viola | Azzurro verso blu | Azzurro uniforme |
| Sfondo | Montagne e lago all'alba | Pianeta, città, luci viola | Montagne, pianeta, blu |

Forma dell'indicatore e dei riquadri è un parametro di presentazione dello stesso componente, non un componente diverso.

## 4. Cambio di tema

1. Le Impostazioni chiedono il nuovo tema al Theme Manager.
2. Il Theme Manager lo valida. Se manca un token, resta attivo il tema corrente e compare un errore.
3. Il servizio pubblica una nuova versione dei token.
4. Shell e applicazioni ridisegnano, con una dissolvenza se le animazioni sono attive.
5. La preferenza si salva nel profilo utente.

Il riavvio non serve. Un'applicazione che non risponde mantiene il vecchio tema senza bloccare le altre.

### Comportamento della libreria

- Vengono controllati sia il tema chiaro sia quello scuro, anche se uno non è attivo: un errore emerge al momento della scelta.
- L'accento personalizzato riceve automaticamente un'etichetta bianca o nera, quella che si legge meglio. Collegamenti e selezione non cambiano con l'accento.
- Il contrasto elevato porta la soglia dei testi a 7:1 e rende solidi i materiali.
- Le preferenze si conservano per ogni utente e raggiungono finestre, cornici e sfondo: [come funziona](../services/preferenze.md).

## 5. Chiaro, scuro e automatico

La specifica richiede le modalità chiara, scura e automatica (cap. 1.3), mentre i riferimenti offrono un tema chiaro e due scuri. **Approvato:** l'utente sceglie un tema chiaro e uno scuro, inizialmente Pure e Cosmic. L'interruttore "Modalità scura" passa dall'uno all'altro; la modalità automatica lo fa in base all'orario.

La posizione del dock resta un'impostazione indipendente: il tema la suggerisce, ma non cambia una scelta già fatta dall'utente.
