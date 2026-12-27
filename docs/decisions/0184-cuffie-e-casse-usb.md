# 0184 — Cuffie, casse e microfoni USB

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto
- **Riferimenti:** specifica, cap. 13.2; decisioni [0048](0048-cambio-di-scheda-audio.md), [0049](0049-tempo-reale-per-l-audio.md), [0110](0110-tastiere-e-mouse-usb.md) e [0111](0111-dischi-usb.md)

## Contesto

Cuffie con microfono, casse e basi USB si collegano a computer acceso. Per NOVA OS erano dispositivi sconosciuti, e il servizio audio non si accorgeva di una scheda nuova.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Versione | **Classe audio 1.0** | La usano quasi tutte le cuffie e le casse, senza driver del produttore |
| | Classe audio 2.0 e 3.0 | Servono per interfacce musicali e frequenze più alte. In seguito |
| Driver | **Lo stesso del controller USB** | Un controller ha un solo driver, come per i dischi |
| Consegna | **Il servizio audio riceve dal driver ogni dispositivo nuovo, con lo stesso protocollo delle schede** | Non serve distinguere una scheda USB dalle altre |
| | Il programma iniziale consegna ogni dispositivo | Una dipendenza in più per ogni collegamento |
| Scelta | **Si usa l'ultimo dispositivo collegato, e quando viene tolto quello precedente** | Chi collega le cuffie vuole sentire da lì |
| | Chiedere ogni volta | Serve l'interfaccia, che non c'è ancora |
| Priorità | **Il driver USB lavora in tempo reale** | Il controller va rifornito ogni pochi millisecondi, altrimenti il suono si interrompe |

## Decisione

Come descritto in [USB](../drivers/usb.md#cuffie-casse-e-microfoni) e [Servizio audio](../audio/servizio-audio.md).

## Conseguenze

- Il servizio audio si avvia anche senza una scheda, se il computer ha un controller USB: le cuffie possono arrivare dopo.
- Anche il microfono passa a quello delle cuffie. Resta acceso solo mentre un programma autorizzato registra.
- In tempo reale il driver USB passa davanti ai programmi ordinari anche per tastiere e dischi. Vale il limite dell'80% di un processore già previsto dalla decisione 0008.
- Il canale consegnato al servizio audio raggiunge solo i dispositivi audio, non i tasti né i dischi.
- Il volume del dispositivo resta sul livello neutro: lo regola il servizio audio.

## Verifica

Test di `nova-usb-audio`, scenari `audio-usb` e `interazione-usb`. **Il microfono USB è provato solo su Linux, con dati simulati**, perché il dispositivo di QEMU sa solo riprodurre. Lo stesso vale per i dispositivi con un orologio proprio. Nessuna prova con dispositivi veri.
