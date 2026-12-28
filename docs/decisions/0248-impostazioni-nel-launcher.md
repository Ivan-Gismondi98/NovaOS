# 0248 — Singole impostazioni nella ricerca del launcher

- **Stato:** Presa per delega, da rivedere con il responsabile del progetto
- **Data:** 28 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per la notte
- **Riferimenti:** decisioni [0103](0103-launcher-e-uscita.md) e [0212](0212-rustyphotos.md)

## Contesto

Il launcher trovava solo applicazioni. Chi cercava «fuso orario» o «volume» doveva aprire le Impostazioni e cercare di nuovo lì.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Risultati | Le impostazioni stanno sotto le applicazioni, con il nome della loro pagina | Il launcher serve prima di tutto ad aprire applicazioni |
| Invio | Apre la prima applicazione. Senza applicazioni, la prima impostazione | Chi già usa il launcher non nota differenze |
| Dove porta | Alla pagina, senza evidenziare la voce | È ciò che fa già la ricerca nelle Impostazioni |
| Impostazioni già aperte | La stessa finestra cambia pagina e passa davanti | Ne esiste una sola per utente |
| Elenco | Nella libreria `nova-settings-index`, usata dai due programmi | Una voce nuova compare in entrambi |
| Confronto | Conta l'inizio delle parole, anche nelle Impostazioni | Con due lettere trovate in mezzo a una parola l'elenco si riempiva di voci estranee |
| Chi può chiederlo | Solo la scrivania, con una richiesta che contiene il nome della pagina | La pagina si può mostrare, non modificare: nessuna scelta cambia da sola |

Il gestore delle applicazioni passa il nome alle Impostazioni all'avvio, o sul canale che hanno già con lui. Un nome sconosciuto viene ignorato.

## Alternative

- **Cambiare un'impostazione direttamente dal launcher.** Più veloce, ma una scelta si potrebbe cambiare per errore, e quelle con la password richiedono comunque la loro pagina.
- **Un indice aggiornato dalle applicazioni.** Permetterebbe a ogni programma di aggiungere le proprie voci. Richiede un permesso e regole contro i nomi ingannevoli: va deciso a parte.

## Conseguenze

- Il protocollo del gestore delle applicazioni ha una richiesta e un messaggio in più.
- Le Impostazioni attendono anche quel canale. Il numero di oggetti che il gestore attende non cambia.

## Verifica

Vedi [Scrivania](../apps/scrivania.md).
