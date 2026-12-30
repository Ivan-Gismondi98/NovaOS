# 0338 — Brave nella versione ufficiale per Linux

- **Stato:** Da rivedere: scelte di dettaglio della terza tappa di un piano approvato il 30 dicembre 2026
- **Data:** 30 dicembre 2026
- **Approvata da:** Il piano dal responsabile del progetto; i dettagli sono in attesa
- **Riferimenti:** [recinto dei programmi Linux](0337-recinto-dei-programmi-linux.md), [VSCodium](../apps/vscodium.md), [Brave](../apps/brave.md)

## Contesto

Il piano prevede Brave accanto a NOVA Browser, che resta il predefinito, con la protezione di Chromium accesa e senza salvare password. Il programma è lo stesso Chromium di VSCodium, ma apre siti sconosciuti: ciò che per un editor era un limite accettabile qui va corretto.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Collegamenti simbolici, con cui Chromium segna che una cartella è in uso | **Ammessi solo verso ciò che non esiste, per la durata del programma** | Sono appunti, e perderli alla chiusura è corretto |
| | Conservati sul disco | Il formato dei dischi non li prevede. Serve una decisione a parte |
| | Finti, senza conservarne la destinazione | Due copie del programma userebbero la stessa cartella |
| Caratteri senza un tasto americano | **La descrizione della tastiera impara dai tasti premuti** | Chromium ignora i tasti che Linux non conosce, e con la tastiera italiana «:», «/» e «è» si perdevano |
| | Una descrizione per ogni disposizione | Il traduttore dovrebbe conoscerle tutte e sapere quale è attiva |
| Lettura di un file con `mmap` da parte di chi può anche scriverlo | **Rifiutata con `ENODEV`** | La memoria sarebbe una copia non aggiornata: SQLite trovava il proprio archivio rovinato. Con l'errore legge normalmente |
| Versione vecchia | **Avviso a ogni avvio dopo trenta giorni** | L'utente può comunque usarlo |
| | Blocco | Toglierebbe l'accesso ai propri dati |

## Decisione

- Il pacchetto contiene i file ufficiali, tranne quelli che servono solo a installarlo su Linux o a raccogliere rapporti sui guasti.
- Le regole per password e dati sull'uso usano il meccanismo previsto da Brave (`/etc/brave/policies`).
- Le cartelle concesse a un programma Linux hanno permessi `0700`: nessun altro programma vi entra, e Chromium lo pretende.
- Riaprire una memoria da `/proc/self/fd` in sola lettura dà un file che si può solo leggere.

## Conseguenze

- Le correzioni valgono per ogni programma Linux. Con la tastiera italiana funzionano ora anche i simboli in VSCodium.
- Un collegamento verso un file esistente dà ancora `EPERM`.
- La prima volta che un tasto produce un carattere diverso da quello americano il programma riceve una nuova descrizione, quindi il tasto risulta premuto e rilasciato subito.
- Il pacchetto si prepara sul computer dell'utente e non si pubblica.

## Verifica

- Su Linux, unit test: disposizione imparata, Bloc Maiusc, caratteri senza tasto.
- QEMU, `linux`: collegamenti, permessi delle cartelle, memoria in sola lettura, `mmap`.
- QEMU, `brave`: apertura, pagine sulla protezione e sulle regole, sito simulato, file scaricato e riletto, film con una nota riconosciuta nel suono riprodotto.
- La versione 8.2 di QEMU sbaglia una lettura di AVX2, `vpgatherdd`, e i film interrompono Brave. Lo scenario usa un processore imitato senza AVX2; con KVM o su un computer vero non serve.
- Non provati: siti veri e un computer vero.
