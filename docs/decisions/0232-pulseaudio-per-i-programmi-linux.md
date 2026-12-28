# 0232 — PulseAudio per i programmi Linux

- **Stato:** Presa durante la delega della notte del 27 dicembre, da rivedere
- **Data:** 28 dicembre 2026
- **Approvata da:** Da approvare
- **Riferimenti:** roadmap, Fase 14B; decisioni [0188](0188-suono-dei-programmi-linux.md), [0192](0192-suono-linux-alsa.md) e [0231](0231-finestre-dei-programmi-linux.md)

## Contesto

I programmi Linux suonavano con ALSA e OSS. Molti di quelli con finestre usano invece PulseAudio, un servizio con cui parlano attraverso una presa locale. Lo stesso protocollo è accettato da PipeWire, il servizio oggi più comune: chi lo usa come PulseAudio non si accorge della differenza.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Interfaccia | Il protocollo di PulseAudio, versione 32; i programmi devono conoscere almeno la 22 | La libreria `libpulse` resta quella contenuta nell'applicazione |
| Dove si traduce | Nel processo del programma, in `compat/nova-linux-pulse` | Come per le finestre: nessun servizio in comune, e nessun privilegio in più |
| Come si trova | Variabile `PULSE_SERVER`, presente solo se il programma ha il servizio audio | Nessuna configurazione. Senza audio il programma lo sa subito |
| Microfono | Il permesso si controlla alla richiesta, anche se il programma chiede di iniziare in pausa. In pausa il microfono si spegne | Il programma riceve «accesso negato», come da un servizio vero |
| Volume | Il programma regola solo i propri flussi | Il volume del computer è dell'utente |
| Campioni | 8, 16, 24 e 32 bit e virgola mobile, su uno o due canali | Sono i formati che i programmi chiedono di solito. La virgola mobile oltre il massimo si limita |
| Memoria condivisa | Non offerta | Il suono passa dalla presa: è poco, e c'è una cosa in meno da controllare |

## Alternative

- **Solo ALSA.** Con il modulo `pulse` di ALSA funziona il contrario, cioè ALSA sopra PulseAudio. I programmi che conoscono solo PulseAudio resterebbero muti.
- **Il protocollo proprio di PipeWire.** È più ampio, cambia ancora e serve soprattutto a collegare programmi tra loro e a riprendere lo schermo. Per suonare, i programmi usano quasi sempre PulseAudio o ALSA.
- **Eseguire il vero PulseAudio.** Un servizio in C da tenere aggiornato, che dovrebbe comunque suonare attraverso ALSA.

## Conseguenze

- Il traduttore del suono serve il programma quando questo chiama il sistema: chi calcola a lungo senza farlo può sentire interruzioni.
- Un programma vede solo i propri flussi, mai quelli degli altri.
- Mancano più di due canali, i formati compressi e il caricamento di suoni brevi nel servizio.
- Le richieste possono essere ostili: una prova ne invia a caso a duemila connessioni, e una richiesta malformata chiude solo la propria.
