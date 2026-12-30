# 0335 — Suoni di sistema più bassi mentre parla il lettore

- **Stato:** Scelta dell'autore durante la delega, da rivedere
- **Data:** 30 dicembre 2026
- **Riferimenti:** REV18; decisioni [0046](0046-servizio-audio.md), [0142](0142-volumi-dei-suoni.md), [0172](0172-voce-italiana.md) e [0275](0275-voce-naturale.md)

## Contesto

Su GhismoPC la voce naturale è pronta così presto che la prima frase cade sul suono di avvio: per oltre due secondi si sentono insieme, e la voce si capisce male. Lo stesso succede con il suono di blocco dello schermo.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Che cosa si abbassa | Solo i suoni di sistema | Musica e video li regola chi li ascolta |
| Di quanto | A volume 50, cioè un ottavo: 18 decibel in meno | Il suono si riconosce ancora, la voce si capisce |
| Come | In 100 millisecondi, sia scendendo sia risalendo | Un salto si sentirebbe |
| Quando risale | Mezzo secondo dopo l'ultima parola | Tra due frasi il volume non va su e giù |
| Chi decide | Il servizio audio: i programmi dichiarano solo il proprio ruolo | È l'unico che sa quando la voce esce davvero |
| Chi può dichiararsi la voce | Solo chi controlla l'audio di tutto il computer | Un'applicazione non deve poter abbassare gli altri |

Il ruolo vale anche per i programmi creati da chi lo dichiara, come volumi e permessi.

## Alternative

- **Ritardare la prima frase fino alla fine del suono di avvio.** Chi non vede lo schermo attenderebbe cinque secondi a ogni accensione.
- **Spegnere i suoni quando il lettore è acceso.** Si perdono informazioni utili proprio a chi non vede.
- **Abbassare tutto, anche le applicazioni.** Molti lettori lo offrono come opzione. Si potrà aggiungere nelle Impostazioni.

## Conseguenze

- Il protocollo del servizio audio passa alla versione 2.
- La scelta non è ancora nelle Impostazioni.
- L'effetto all'ascolto va giudicato da chi usa davvero un lettore.

## Verifica

Su Linux: discesa e risalita graduali, attesa tra due frasi, volume giusto per un suono che parte più tardi, ruoli ereditati e messaggi errati. In QEMU, scenari `audio` e `audio-hda`: un brano suonato mentre parla la voce esce ridotto esattamente a un ottavo, e un programma senza permesso non può dichiararsi la voce.
