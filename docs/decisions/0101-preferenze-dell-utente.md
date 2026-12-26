# 0101 — Preferenze dell'utente

- **Stato:** Tappa approvata; dettagli scelti dall'autore, da rivedere
- **Data:** 26 dicembre 2026
- **Approvata da:** Responsabile del progetto, con il piano operativo della tappa 13.2
- **Riferimenti:** specifica, cap. 1.3 e Fase 13; REV8; decisioni [0062](0062-servizio-grafico.md) e [0100](0100-componenti-nelle-finestre.md)

## Contesto

Il tema era fisso per cornici e sfondo, e ogni applicazione ne sceglieva uno per sé. Barra, dock e Impostazioni hanno bisogno di scelte comuni, conservate per ogni utente.

## Decisione

Approvato con il piano:

| Tema | Scelta |
|---|---|
| Dove stanno | Un servizio isolato, `preferenze`, l'unico a scriverle |
| Formato | Un file di testo leggibile per utente, con il numero di versione |
| Chi le cambia | La sessione dell'utente; dalla tappa 13.5 anche RustySettings |
| Applicazioni | Ricevono solo ciò che serve per disegnare, senza permesso |
| Sfondo | Quello del tema, finché l'utente non ne sceglierà uno |
| Aspetto automatico | Segue l'orologio del computer così com'è, senza fuso orario |
| File rovinato | Valori iniziali, copia conservata, nota nel registro |
| Ospite | Preferenze solo in memoria |

Scelto durante lo sviluppo, da rivedere:

| Tema | Scelta | Motivo |
|---|---|---|
| Avviso alle applicazioni | Un evento delle finestre, `Styled`, inviato dal servizio grafico | Un'applicazione non ha un canale verso le preferenze, quindi non può nemmeno tentare di cambiarle |
| Aspetto automatico | Lo risolve il servizio grafico: i programmi ricevono un tema chiaro o scuro | Finestre e cornici passano dall'uno all'altro insieme |
| Tramite | Il programma iniziale legge le preferenze e le consegna al servizio grafico | È l'unico a sapere chi usa il computer; i due servizi non si conoscono |
| Lettura e modifica | Un file con nomi sconosciuti si legge ignorandoli; una modifica che ne contiene viene rifiutata per intero | Un file di una versione successiva resta utilizzabile, un errore di chi modifica si vede subito |
| Posto delle finestre | Su una scrivania vuota la prima finestra torna al centro | Prima dipendeva da quante ne avevano aperte gli utenti precedenti |

## Alternative scartate

- **Un canale di sola lettura per ogni applicazione.** Un altro canale da proteggere, e due fonti che possono dire cose diverse nello stesso momento.
- **Preferenze nella cartella personale.** Un'applicazione con il permesso sui documenti potrebbe cambiarle.
- **Un registro unico per tutto il sistema.** Un danno riguarderebbe tutti gli utenti.

## Conseguenze

- Chi scrive un'applicazione non sceglie più il tema: riceve `restyled`.
- Una preferenza introdotta da una versione successiva si perde se quella precedente salva di nuovo il file.
- La scelta sulla trasparenza si conserva ma non ha ancora effetto.

## Verifica

Prove di `nova-preferences`, `nova-window-manager` e `nova-compositor` su Linux; scenario `preferenze`. Il dettaglio è in [Preferenze](../services/preferenze.md#prove).
