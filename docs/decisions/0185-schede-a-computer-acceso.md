# 0185 — Schede PCI Express collegate a computer acceso

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto
- **Riferimenti:** specifica, cap. 10 e 13; decisioni [0012](0012-dispositivi-e-driver.md), [0013](0013-gestore-dei-dispositivi.md), [0014](0014-isolamento-dei-dispositivi.md) e [0110](0110-tastiere-e-mouse-usb.md)

## Contesto

L'elenco dei dispositivi si formava una volta sola, all'avvio. Schede ExpressCard, dischi U.2, alloggiamenti dei server e ciò che si collega tramite Thunderbolt arrivano invece a computer acceso.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Avvisi | **Interrupt del collegamento, previsti da PCI Express** | Uguali su ogni computer, senza eseguire codice del firmware |
| | Metodi ACPI | Servono per le macchine più vecchie, e richiedono di interpretare il codice AML del firmware nel kernel |
| Chi segue gli alloggiamenti | **Un thread del kernel** | Assegna indirizzi, isolamento e interrupt, che nessun programma può toccare |
| | Un driver | Dovrebbe poter scrivere la configurazione dei collegamenti, e quindi raggiungere i dispositivi altrui |
| Indirizzi | **Solo nelle finestre che il firmware ha lasciato al collegamento** | Non sposta i dispositivi già in uso |
| | Ridistribuire le finestre | Richiede di fermare gli altri driver. In seguito, per le basi con più dispositivi |
| Rimozione con il pulsante | **Si chiede al driver di lasciare il dispositivo, e dopo 10 secondi si spegne comunque** | Un driver bloccato non può trattenere la scheda |
| | Attendere sempre il driver | L'utente non potrebbe più toglierla |
| Rimozione improvvisa | **Il dispositivo si considera perso e il driver si chiude** | I registri di un dispositivo assente si leggono come uno: i driver lo trattano già come un errore |
| Riuso del posto | **Solo quando nessuno vede più i vecchi registri** | Una scheda nuova riceve gli stessi indirizzi: un programma rimasto indietro userebbe quella sbagliata |

## Decisione

Come descritto in [Dispositivi](../kernel/dispositivi.md#collegamento-a-computer-acceso) e [Gestore dei dispositivi](../drivers/gestore-dei-dispositivi.md#dispositivi-collegati-e-tolti).

## Conseguenze

- Il canale tra kernel e programma iniziale resta aperto. Il programma iniziale consegna ogni dispositivo nuovo al gestore, che sceglie il driver come all'avvio.
- L'isolamento della memoria vale dal primo istante. Una scheda che nessuna unità controllerebbe viene rifiutata, se le altre sono isolate.
- Su un computer con alloggiamenti il servizio audio e quello dei dischi esterni partono anche senza una scheda, e ne riservano la memoria.
- Una scheda collegata dall'esterno può essere ostile. Non raggiunge la memoria altrui, ma il suo driver si avvia senza chiedere: la conferma dell'utente richiede l'interfaccia, ed è una questione da decidere prima della distribuzione.

## Verifica

Test di `nova-pci` e scenario `schede-a-caldo`. **Provato solo con gli alloggiamenti simulati da QEMU.** La rimozione senza preavviso non è provata: QEMU preme sempre il pulsante prima di togliere un dispositivo.
