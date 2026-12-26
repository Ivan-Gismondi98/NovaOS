# 0066 — Installazione delle versioni del sistema

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** specifica, cap. 39.2-39.4; roadmap, Fase 14; decisioni [0061](0061-installazione-dei-pacchetti.md) e [0065](0065-versioni-del-sistema.md)

## Contesto

La decisione 0065 prevede due posti per il sistema. Mancava il modo di riempire quello libero da NOVA OS, senza dare a un programma l'accesso all'intero disco.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Contenuto | **Le due partizioni intere, a blocchi da 1 MiB** | Il risultato è identico a quello pubblicato e provato |
| | I singoli file | Servirebbe scrivere due filesystem; il risultato dipenderebbe da ciò che c'era prima |
| Controllo | **Firma dell'elenco delle impronte, poi ogni blocco prima di scriverlo** | Un'immagine alterata si ferma al primo blocco sbagliato |
| | Una sola impronta alla fine | Si scriverebbe tutto prima di accorgersene |
| Chi scrive | **Un servizio che raggiunge solo stato e posto libero** | Non può toccare la versione in uso né i dati |
| | Il programma iniziale | Leggerebbe dati non fidati con i privilegi più alti |
| Chiave | **Un file nel volume del sistema** | Ogni versione, già verificata, stabilisce chi firma la successiva |
| Autorizzazione | **Un amministratore che ripete la password, come per le applicazioni** | Stesso biglietto monouso del servizio di identità |
| Riavvio | **Lo chiede il programma di accesso, a sessioni chiuse** | Nessuna applicazione può interrompere il lavoro degli altri |

## Decisione

Come descritto in [Versioni del sistema](../boot/versioni-del-sistema.md#installazione).

## Conseguenze

- Un'immagine contiene sempre tutto il sistema: la dimensione degli aggiornamenti si potrà ridurre in seguito.
- Si accettano solo versioni successive a quella attiva. Tornare indietro riguarda solo l'avvio di prova.
- La chiave delle prove è pubblica e non protegge nulla. Quella vera andrà creata e conservata dal responsabile del progetto prima di una distribuzione.

## Verifica

Prove di `boot/nova-system-image` e `services/nova-update-protocol`; `cargo nova run --scenario aggiornamento`.
