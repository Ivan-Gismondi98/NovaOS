# 0330 — Programmi con molti thread

- **Stato:** Da rivedere
- **Data:** 30 dicembre 2026
- **Approvata da:** Il Señor ha approvato VSCodium; le scelte tecniche sono dell'autore
- **Riferimenti:** decisioni [0008](0008-thread-e-scheduler.md), [0032](0032-limiti-delle-risorse.md), [0236](0236-motore-di-nova-browser.md) e [0323](0323-programmi-che-collaborano.md), [thread](../kernel/thread.md), [ora](../compat/programmi-linux.md#ora)

## Contesto

VSCodium è formato da sette o otto processi e supera i 112 thread concessi a un'applicazione: il suo terminale interno non partiva. In tutto il computer ne erano ammessi 256.

Con una cartella aperta, la shell del terminale non riusciva poi ad avviare i comandi. Ogni processo che ne avvia altri teneva nel kernel una copia del traduttore, fino a finire lo spazio dei programmi; e ognuno occupa una decina dei 191 canali verso il servizio dei file.

Era anche lento, per due motivi che riguardano ogni programma Linux con molti thread. Metà delle sue richieste al sistema chiede solo l'ora, e ognuna faceva il giro più lungo. Inoltre ogni lettura o scrittura svegliava tutti i thread in attesa di un file qualsiasi, che poi tornavano ad attendere.

## Decisione

| Tema | Scelta | Motivo |
|---|---|---|
| Thread in tutto il computer | 1024 | Bastano a due o tre programmi come VSCodium |
| Scelta del prossimo thread | Il kernel esamina solo i posti fino all'ultimo occupato | La decisione 0236 aveva rinunciato ad alzare il massimo, perché li esaminava tutti |
| Thread della sessione | 768 | Come prima, tre quarti del totale: gli altri restano ai servizi |
| Thread di un'applicazione | 384 per i programmi Linux che dichiarano quanta memoria usano. Per gli altri nulla cambia: 64, o 112 con il motore delle pagine | Li dividono tra molti processi. Ogni processo ne ha comunque al massimo 128 |
| Traduttore da avviare nei nuovi processi | Uno per applicazione, che i processi si passano | Prima ognuno ne creava una copia |
| Oggetti attesi insieme, e quindi canali del servizio dei file | 512 invece di 192 | Bastano a una cinquantina di processi. Chi ne attende fino a 16 non prepara più lo spazio per tutti |
| Ora | Una piccola libreria in ogni programma Linux, come su Linux | La libreria C la cerca già: i programmi non cambiano |
| Risvegli | Solo chi attende il file letto o scritto | Gli altri non hanno nulla da controllare |
| Attesa tra thread dello stesso processo | Qualche tentativo prima di riposare | Una richiesta dura di solito meno di un riposo |

## Alternative

- **Meno processi in VSCodium.** Le opzioni di Chromium che li riducono non sono sostenute dagli autori.
- **Un solo canale dei file per processo.** Ne basterebbero molti meno, ma cambia il protocollo del servizio dei file.
- **Un elenco dei soli thread pronti.** Più veloce con centinaia di thread attivi, ma cambia lo scheduler più del necessario. Si può fare dopo.

## Conseguenze

- Il kernel occupa circa 1 MB in più.
- Il servizio dei file può avere 1024 handle invece di 256, come i programmi grandi.
- Un programma difettoso può creare più thread di prima, ma non tutti quelli della sessione.

## Verifica

- Prove di `nova-scheduler`, e di `nova-linux-abi` per la libreria dell'ora, che anche la libreria C di Ubuntu carica e legge.
- Scenario `linux`: ora letta anche da un processo copiato.
- Scenario `file`: il servizio serve più di 460 canali insieme e rifiuta quelli oltre il limite.
- Scenario `codium`: la shell del terminale interno elenca i documenti. L'editor completo compare dopo circa 40 secondi invece di 120, con il processore imitato da QEMU.
