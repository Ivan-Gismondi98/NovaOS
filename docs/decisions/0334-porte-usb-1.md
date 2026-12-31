# 0334 — Porte USB 1.1 con controller OHCI

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** proposta durante il lavoro notturno delegato il 30 dicembre 2026
- **Riferimenti:** Fase 7 della roadmap; decisioni [0110](0110-tastiere-e-mouse-usb.md) e [0278](0278-porte-usb-2-senza-controller-3.md); specifica OpenHCI 1.0a

## Contesto

Prima del 2009 circa un controller EHCI usava solo i dispositivi veloci. Tastiere e mouse passavano a un secondo controller, di tipo UHCI sui computer Intel e OHCI su quasi tutti gli altri. NOVA OS non aveva un driver per nessuno dei due: lì una tastiera USB non funzionava.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Quale prima | OHCI | Usa registri in memoria, come gli altri. UHCI usa porte di I/O, che il kernel non concede ai driver |
| Programma | Lo stesso driver `usb` | Tastiere, dischi e concentratori si riconoscono e si usano allo stesso modo |
| Struttura | L'esecutore di comandi e lavori, prima dentro `nova-ehci`, passa in `drivers/nova-usb-engine`. `nova-ehci` e `nova-ohci` offrono registri ed elenchi | Dispositivi, indirizzi e avvisi sono uguali per i due controller |
| Fine dei lavori | Si legge dalla coda, senza l'elenco dei trasferimenti conclusi del controller | È una lettura sola, e quell'elenco serve soprattutto con gli interrupt |
| Dati più brevi del previsto | Le parti in mezzo a un lavoro fermano la coda, l'ultima no | Le parti successive aspetterebbero dati che non arrivano |
| Dispositivi lenti su una porta EHCI | Passano all'altro controller se il computer ne ha uno | È il modo previsto dalla specifica EHCI |
| Consegna dal firmware | La chiede il driver, e attende al massimo mezzo secondo | Per OHCI passa dai registri, che il driver può scrivere |

## Alternative

- **Un esecutore separato per OHCI:** nessuna modifica a `nova-ehci`, ma circa 400 righe ripetute.
- **UHCI per primo:** è più diffuso tra i vecchi computer Intel, ma richiede di concedere porte di I/O ai driver, una scelta sulla sicurezza da prendere a parte.

## Conseguenze

- I computer Intel precedenti al 2009 circa restano senza tastiera USB, se il firmware non la simula come PS/2. Il driver che mancava è nella decisione [0384](0384-porte-usb-1-intel.md).
- L'audio USB non funziona su questi controller, come su EHCI.
- A 12 Mbit/s una chiavetta legge al massimo circa 1 MB al secondo.

## Verifica

Vedere [Prove](../drivers/usb.md#prove). Mai provato su un computer fisico.
