# 0187 — Scelta del dispositivo audio

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0048](0048-cambio-di-scheda-audio.md) e [0184](0184-cuffie-e-casse-usb.md)

## Contesto

Il servizio audio usa sempre l'ultimo dispositivo USB collegato. Chi ha le casse sul monitor e le cuffie sulla scrivania non poteva decidere da dove far uscire il suono, né sapere quali dispositivi ci fossero.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Portata | **Una scelta per tutto il computer** | È ciò che serve quasi sempre, con un solo comando |
| | Una scelta per ogni programma | Utile, per esempio, per le chiamate. Richiede più schede in uso insieme |
| Direzioni | **Uscita e microfono separati** | Si può ascoltare dalle cuffie e parlare al microfono del computer |
| Durata | **Finché il dispositivo resta collegato** | Riconoscerlo dopo richiede un'identità stabile, e molti dispositivi non hanno un numero di serie |
| | Per sempre, tra le preferenze dell'utente | Con l'interfaccia, in seguito |
| Dispositivo nuovo dopo una scelta | **La scelta resta** | Chi ha scelto non vuole che il suono si sposti da solo |
| Nome | **Quello comunicato dal dispositivo USB** | È lo stesso stampato sulla confezione |
| | Un elenco di marche e modelli | Da mantenere, e sempre incompleto |
| Chi può scegliere | **Solo chi controlla l'audio del computer** | È lo stesso permesso del volume generale: le applicazioni non lo hanno |

## Decisione

Come descritto in [Servizio audio](../audio/servizio-audio.md#uso).

## Conseguenze

- L'interfaccia può mostrare i dispositivi e cambiarli senza altri permessi.
- Le applicazioni non vedono i nomi dei dispositivi, che aiuterebbero a riconoscere un computer.
- Il nome arriva da un dispositivo sconosciuto: si accorcia a 64 byte e perde i caratteri di controllo e quelli che cambiano il verso del testo.
- Un dispositivo che rifiuta di dire il proprio nome funziona lo stesso. Uno che non risponde affatto viene riconosciuto da capo, come per ogni altra richiesta.

## Verifica

Test di `nova-usb`, `nova-sound` e `nova-audio-protocol`, dati casuali con `nova-fuzz`, scenario `audio-usb`. La scelta del microfono è provata solo per gli errori: in QEMU le cuffie USB sanno solo riprodurre.
