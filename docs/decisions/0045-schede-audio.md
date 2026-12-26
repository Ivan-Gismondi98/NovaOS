# 0045 — Schede audio

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate: il responsabile del progetto ha chiesto di proseguire in autonomia, tranne che per le fasi grafiche
- **Riferimenti:** specifica, cap. 27.1; Fase 11; decisioni [0013](0013-gestore-dei-dispositivi.md) e [0033](0033-schede-di-rete.md)

## Contesto

La Fase 11 comincia da riproduzione e registrazione. Mixer, volume e permesso del microfono spettano al servizio audio, che arriverà dopo: qui si decide solo come una scheda scambia il suono con chi la usa.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Un messaggio per ogni blocco di suono | Nessun nuovo meccanismo | Una chiamata al kernel per blocco, nei momenti in cui il ritardo conta di più |
| Ogni scheda con i propri formati | Nessuna conversione | Ogni client deve conoscerli tutti |
| **Fila in memoria condivisa, con un solo formato** | Client e driver semplici; il ritardo dipende solo da quanto suono si prepara | Chi ha altri formati deve convertire |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Scambio | Una porta per direzione, con una fila di 32 periodi e due eventi, come per le [schede di rete](0033-schede-di-rete.md) | Meccanismo già provato: client difettosi e sostituiti non fermano il driver |
| Formato | 48000 campioni al secondo, due canali, 16 bit | Lo accettano quasi tutte le schede; le conversioni spettano al servizio audio |
| Periodo | 240 campioni, cioè 5 millisecondi | Abbastanza corto per un ritardo basso, senza troppi interrupt |
| Ritardo | Un periodo riprodotto libera il posto solo quando la scheda lo ha restituito | Il client sa quanto suono deve ancora uscire e decide quanto prepararne |
| Client | Uno alla volta per direzione | Unire i suoni di più programmi spetta al mixer |
| Fila vuota o piena | Senza dati la scheda tace; chi registra e non legge perde i periodi nuovi | Il driver non attende mai un client |
| Chiusura del gestore dei dispositivi | Prima chiude i canali e attende un secondo, poi ferma i driver rimasti | Un driver può così lasciare il dispositivo in ordine, vedere sotto |

## Conseguenze

- QEMU, compresa la versione 10.0, non abbandona i periodi in sospeso quando la scheda viene ripristinata: li conclude più tardi, scrivendo pochi byte in memoria che può essere di altri. Il driver li riprende prima di terminare. Se invece viene interrotto di colpo il problema resta, solo in QEMU. Il codice in sviluppo di QEMU è già corretto.
- Si usa una sola uscita e un solo ingresso per scheda, i primi adatti.

## Verifica

Test di `nova-sound` e scenario `audio`. Uso e limiti sono in [Schede audio](../drivers/schede-audio.md).
