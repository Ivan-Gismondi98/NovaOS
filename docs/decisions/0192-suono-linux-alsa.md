# 0192 — Interfaccia ALSA per i programmi per Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisione [0188](0188-suono-dei-programmi-linux.md)

## Contesto

Quasi tutti i programmi per Linux suonano tramite ALSA. Con il solo `/dev/dsp` ogni applicazione doveva contenere un componente aggiuntivo e una configurazione, e la registrazione non era mai stata provata.

## Alternative

| Tema | Alternativa | Motivo |
|---|---|---|
| Come offrire ALSA | **I dispositivi `/dev/snd` nel traduttore** | Funziona la libreria originale contenuta nell'applicazione, senza configurazione |
| | Configurazione aggiunta alle applicazioni | Serve anche il componente per OSS, che molte non contengono |
| | Un'altra versione della libreria di ALSA | Va mantenuta, e chi include la propria non la userebbe |
| Memoria condivisa con il dispositivo | **Assente** | La libreria la sostituisce da sola con letture e scritture |
| | Simulata | Il traduttore dovrebbe spostare il suono anche quando il programma non lo chiama |
| Programma in ritardo | **Silenzio, senza segnalare un errore** | Il suono riprende da solo |
| | L'errore previsto da ALSA | Alcuni programmi si fermano, e lo spazio breve di NOVA OS lo renderebbe frequente |

## Decisione

Come descritto in [Programmi per Linux](../compat/programmi-linux.md#suono). `/dev/dsp` resta disponibile. I permessi non cambiano: senza quello del microfono non si apre il dispositivo che registra.

## Conseguenze

- Le applicazioni che usano ALSA non hanno bisogno di configurazione.
- PulseAudio e PipeWire mancano ancora. Molti programmi, se non li trovano, usano ALSA.

## Verifica

Test di `nova-linux-abi`, scenario `linux-audio` con `aplay` e `arecord` di Ubuntu.
