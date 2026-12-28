# 0214 — Un solo file dalle copie di sicurezza

- **Stato:** Scelte prese durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 27 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** specifica, cap. 22.8; decisioni [0077](0077-copie-di-sicurezza.md) e [0209](0209-pagina-delle-copie.md)

## Contesto

Dalle Impostazioni si potevano ripristinare solo tutti i documenti di una copia. Per recuperare un file serviva lo spazio di tutti gli altri. La 0209 lasciava aperta la scelta di singoli file.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Dove | Nella pagina delle copie, pulsante «Sfoglia» accanto a ogni copia | Chi cerca un file perduto è già lì |
| Che cosa si vede | I documenti, prima le cartelle, con nome e dimensione. Senza ciò che RustyFiles nasconde | È la stessa vista a cui l'utente è abituato |
| Dove arriva | In una cartella nuova dentro a `Documenti/Ripristinati`, come un ripristino intero | Il file di adesso non viene mai sostituito |
| Chi lavora | Il programma delle copie legge l'archivio. Le Impostazioni ricevono nomi e dimensioni, una voce per volta | Le Impostazioni continuano a non avere disco, chiave e contenuti |
| File danneggiato nella copia | Non si ripristina, e la pagina lo dice | Vale già per i ripristini interi |

## Alternative

- **Le versioni precedenti dal menu di un file in RustyFiles.** Comode, ma RustyFiles dovrebbe parlare con il programma delle copie, e un file eliminato non ha un menu. Si possono aggiungere dopo.
- **Rimettere il file al suo posto.** Più diretto, ma potrebbe sostituire una versione più recente.

## Conseguenze

- Le Impostazioni vedono i nomi dei documenti di una copia mentre l'utente la sfoglia.
- L'elenco dell'ultima copia aperta resta nella memoria del programma delle copie finché il disco è collegato.
- Un percorso oltre i 900 byte si ripristina solo insieme alla cartella che lo contiene.

## Verifica

Vedi [Copie di sicurezza](../storage/copie-di-sicurezza.md#prove).
