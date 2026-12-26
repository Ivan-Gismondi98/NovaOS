# 0046 — Servizio audio

- **Stato:** Approvata per delega, da rivedere con il responsabile del progetto
- **Data:** 26 dicembre 2026
- **Approvata da:** Claude, con le opzioni consigliate: il responsabile del progetto ha chiesto di proseguire in autonomia, tranne che per le fasi grafiche
- **Riferimenti:** specifica, cap. 27.1; Fase 11; decisioni [0035](0035-collocazione-della-rete.md) e [0045](0045-schede-audio.md)

## Contesto

Il driver di una scheda audio serve un solo client per direzione. Più programmi devono poter suonare insieme, ognuno con il proprio volume, e il microfono va concesso solo a chi ha il permesso.

## Alternative

| Scelta | Vantaggi | Svantaggi |
|---|---|---|
| Mixer dentro il driver | Un passaggio in meno | Permessi e volumi ripetuti in ogni driver, accanto al codice che comanda l'hardware |
| Un messaggio per ogni periodo | Nessuna memoria condivisa | Ogni programma causa almeno due chiamate al kernel ogni 5 millisecondi |
| **Servizio isolato, con una porta in memoria condivisa per ogni suono** | Driver semplici, regole in un punto solo, un programma lento non ferma gli altri | Un passaggio e una copia in più |

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Porte | Le stesse della [scheda audio](../drivers/schede-audio.md), più un canale che si chiude quando la porta non vale più | Un solo meccanismo, già provato |
| Unione | Somma dei campioni; ciò che supera il massimo si ferma al massimo | Un solo suono a volume pieno esce identico; un limitatore può aggiungersi dopo |
| Volume | Da 0 a 100, applicato al cubo, più il silenzio | L'orecchio percepisce così variazioni quasi uniformi |
| Cambi di volume | Graduali, in 5 millisecondi | Un salto si sente come un disturbo |
| Permessi | Riprodurre, registrare e controllare tutto il computer, separati | Il volume generale e lo stato degli altri non servono alle applicazioni |
| Programmi creati da altri | Volume e permessi non superano mai quelli di chi li ha creati | Un'applicazione non aggira i limiti avviandone un'altra |
| Revoca | Immediata: la porta si chiude | Un permesso tolto a metà registrazione deve avere effetto subito |
| Microfono | Acceso solo mentre un programma registra, con un indicatore leggibile da chi controlla l'audio | L'utente deve poter sapere quando è in uso |
| Suono preparato in anticipo | 20 millisecondi | Compromesso provvisorio, da misurare su hardware reale |
| Uscita | Si ferma dopo un secondo di silenzio | Risparmia lavoro senza interrompere suoni vicini tra loro |
| Scheda o driver fermi | Il servizio termina e viene riavviato; le porte si chiudono. Sostituita dalla decisione [0048](0048-cambio-di-scheda-audio.md) | Riparte sempre da uno stato noto |

## Conseguenze

- Il servizio lavora un numero limitato di periodi per volta: una scheda più veloce del previsto non può impedirgli di servire i programmi. Il difetto è emerso nelle prove con il computer molto carico.
- Nelle prove il registratore di QEMU rispetta ora i propri tempi: prima leggeva il file di continuo, togliendo tempo al resto della macchina virtuale.

## Verifica

Test di `nova-audio-protocol` e `nova-audio-core`, scenario `audio`. Uso e limiti sono in [Servizio audio](../audio/servizio-audio.md).
