# 0246 — Greco, cirillico e lettere dell'Europa centrale

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0200](0200-disposizione-della-tastiera.md) e [0204](0204-altre-tastiere-e-tasti-morti.md)

## Contesto

Il carattere dell'interfaccia aveva solo le lettere dell'Europa occidentale. Un file con un nome polacco, ceco, greco o russo mostrava riquadri vuoti, e nessuna disposizione permetteva di scriverlo.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Caratteri | **Tre file in più, dallo stesso Noto Sans, usati solo per ciò che manca nel primo** | I testi esistenti restano identici punto per punto. Circa 190 KB per ogni programma con finestra |
| | Un solo file più grande | Potrebbe cambiare tutti i testi, e contiene gli stessi dati |
| | Caratteri condivisi tra i programmi | Risparmierebbe memoria. È un lavoro a sé, da misurare |
| Larghezza | **Fissata a 87,5%** | È l'unica usata, e dimezza i file |
| Disposizioni | **Polacca, greca, russa e ucraina** | Coprono i tre alfabeti d'Europa. Le tabelle sono confrontate con `xkeyboard-config` |
| Lettere latine | **Un passaggio alla disposizione americana** | Indirizzi, comandi e molte password le richiedono |
| | Un elenco di disposizioni tra cui girare | Utile a chi ne usa tre: si può aggiungere |
| Scorciatoia del passaggio | **Ctrl+Sistema+Spazio** | Sistema+Spazio apre le applicazioni. Con una disposizione latina resta libera |
| Dove si vede | **Un pulsante nella barra, solo per chi ha due disposizioni** | Per gli altri la barra non cambia |

## Conseguenze

- La scrivania sa quale disposizione è in uso e può cambiarla con l'altra. Prima lo sapeva solo la schermata di accesso. Le altre applicazioni continuano a non saperlo.
- Nelle scorciatoie contano le lettere latine, dove le hanno le tastiere americane.
- Nella greca `ΐ` e `ΰ` si scrivono con AltGr, perché sui tasti non sono stampate.
- Maiusc e Bloc Maiusc insieme danno ora la minuscola anche per `ö`, `ñ` e simili, come per le altre lettere.

## Verifica

- Su Linux: ogni tasto delle disposizioni nuove, con e senza Maiusc; frasi in dieci lingue, tutte con le loro lettere; il passaggio e chi può chiederlo.
- Scenario `scorciatoie` in QEMU: `mario` sceglie la tastiera greca, scrive una parola accentata, passa alle lettere latine con la scorciatoia e torna indietro dalla barra.
- Le tastiere polacca, russa e ucraina sono provate solo su Linux.
