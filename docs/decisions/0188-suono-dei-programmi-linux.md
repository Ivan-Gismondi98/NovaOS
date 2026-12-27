# 0188 — Suono dei programmi per Linux

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 27 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate, come chiesto dal responsabile del progetto per le fasi non grafiche
- **Riferimenti:** decisioni [0067](0067-programmi-linux.md) e [0074](0074-applicazioni-linux.md)

## Contesto

I programmi per Linux non potevano né riprodurre né registrare: NOVA OS non offriva loro alcun dispositivo audio.

## Alternative

| Alternativa | Motivo |
|---|---|
| **`/dev/dsp`, l'interfaccia OSS** | Un solo file da scrivere e circa venti richieste. Molti programmi la usano direttamente, e la libreria di ALSA la raggiunge con un suo componente già distribuito da Ubuntu |
| I dispositivi del kernel per ALSA, `/dev/snd` | Usati da quasi tutti i programmi, ma con strutture molto più ampie e memoria condivisa con il kernel |
| Un servizio PulseAudio o PipeWire | Il più usato dai programmi con finestre, che oggi non funzionano. Richiede prese locali con nome |

## Decisione

Come descritto in [Programmi per Linux](../compat/programmi-linux.md#suono). Il traduttore converte il formato e il numero di campioni al secondo: il servizio audio continua a riceverne uno solo.

I permessi sono quelli dell'applicazione: riprodurre è permesso a tutte, il microfono solo a chi lo ha ottenuto. Chi apre il dispositivo in lettura e scrittura accende il microfono alla prima lettura, non prima.

## Conseguenze

- Un programma che usa ALSA suona se la sua applicazione contiene il componente per OSS e tre righe di configurazione.
- Il kernel e il servizio audio non cambiano.
- L'interfaccia di ALSA, o un servizio PulseAudio, si potrà aggiungere accanto a questa.

## Verifica

Test di `nova-linux-abi`, scenario `linux-audio`: ciò che esce dalla scheda deve coincidere campione per campione con i brani. Con `aplay` e `mpg123` di Ubuntu la prova è stata fatta a mano. La registrazione si è provata solo negata.
