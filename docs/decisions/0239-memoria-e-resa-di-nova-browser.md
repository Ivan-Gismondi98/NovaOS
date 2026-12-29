# 0239 — Memoria e resa delle pagine in NOVA Browser

- **Stato:** Approvata per delega; i dettagli sono da rivedere
- **Data:** 29 dicembre 2026
- **Approvata da:** Il Señor ha chiesto queste correzioni il 29 dicembre 2026, dopo aver provato siti veri
- **Riferimenti:** specifica, cap. 22; decisioni [0236](0236-motore-di-nova-browser.md), [0237](0237-finestra-di-nova-browser.md) e [0238](0238-siti-veri.md)

## Contesto

Alla prima prova su un computer vero l'accesso a un sito cadeva dopo meno di un minuto, e molte icone non si vedevano.

- **L'accesso cadeva perché il motore finiva la memoria.** Si chiudeva, e con lui sparivano i cookie, che vivono solo lì. Il limite di 1 GiB scritto nella decisione 0238 non era quello reale: la sessione lasciava a browser e motore insieme 896 MiB. GitHub, Repubblica, Reddit e Stack Overflow bastavano a superarlo.
- **Le icone mancavano perché Servo ignora i fogli di stile dentro agli `<svg>` in linea.** I siti di oggi colorano così quasi tutte le icone.
- **Alcuni riquadri erano troppo stretti**, perché Servo calcola la larghezza minima di una riga flex come quella del solo elemento più largo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Memoria del motore | Fino a 2,5 GiB, più 128 MiB per la finestra | Un browser di oggi ne usa altrettanta con qualche pagina pesante |
| Memoria per il resto | Il gestore delle applicazioni lascia sempre libero almeno un ottavo della memoria disponibile, e mai meno di prima | Una pagina non deve togliere la memoria al sistema |
| Spazio per l'immagine della pagina | Almeno 3840×2160, circa 32 MiB, anche con uno schermo più piccolo (29 dicembre) | Si prepara una volta sola, con il motore. Ingrandendo la finestra di una macchina virtuale lo schermo cresce, e la pagina restava 1280×800 in un angolo |
| Icone | Una modifica a `servo-layout`: nella copia dell'icona da disegnare si scrivono i valori già calcolati dal foglio di stile | Corregge tutti i siti, senza casi particolari |
| Righe flex | La stessa modifica somma le larghezze minime degli elementi, se la riga non va a capo | È ciò che fanno gli altri browser |

## Conseguenze

- Su un computer con 2 GB il limite resta la memoria libera: i siti pesanti possono ancora chiudere il motore.
- Le copie modificate di Servo sono due, `servo-net` e `servo-layout`: a ogni nuova versione vanno rivedute. Nulla è stato inviato agli autori: lo decide il responsabile del progetto.
- Un'icona con più colori diversi occupa più memoria, perché ogni colore è una copia.

## Alternative

- **Conservare i cookie fuori dal motore.** L'accesso sopravviverebbe alla chiusura, ma la pagina andrebbe comunque persa. Resta utile, ed è un lavoro a parte.
- **Correggere i singoli siti.** Non vale per il sito successivo.
