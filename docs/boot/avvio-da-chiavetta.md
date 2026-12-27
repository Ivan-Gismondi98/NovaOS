# Avvio da una chiavetta

NOVA OS può partire da una chiavetta o da un disco USB esterno, senza installare nulla sul computer. Le scelte e i motivi sono nella decisione [0160](../decisions/0160-avvio-da-chiavetta.md).

**La chiavetta non si può ancora creare:** oggi esiste solo come disco simulato in QEMU.

## Come funziona

La chiavetta contiene le stesse partizioni di un disco [installato](installazione.md): due versioni del sistema e i dati. Preferenze, file e applicazioni restano quindi sulla chiavetta, e si ritrovano su qualsiasi computer la avvii.

1. Il firmware avvia dalla chiavetta kernel e driver.
2. `services/nova-system` cerca il disco che contiene la partizione da cui è partito: prima tra quelli interni, poi tra quelli USB. Un disco USB può comparire dopo secondi, e la ricerca dura al massimo 20.
3. Gli altri dischi USB tornano liberi e passano al [gestore dei dischi esterni](../storage/dischi-esterni.md). Quello del sistema non compare tra i dischi esterni, quindi nessun programma lo può preparare o svuotare.

I dischi interni si leggono soltanto per riconoscere le partizioni. Il sistema non li modifica e non li mostra.

## Se la chiavetta viene tolta

Il sistema si interrompe: le applicazioni si chiudono e le modifiche non ancora scritte si perdono. Poi continua a cercare la chiavetta, e riparte da solo quando viene ricollegata, anche a un'altra porta. Lo stesso accade con un disco interno che smette di rispondere, se il computer ha un controller USB.

## Prove

In QEMU, `sistema-usb`: il computer ha un disco interno vuoto e due chiavette, e parte da quella con il sistema. La chiavetta viene tolta durante l'avvio e ricollegata: il sistema riparte e arriva alla fine della sessione. Poi Linux controlla i filesystem.

## Limiti attuali

- Manca il comando che crea la chiavetta.
- Le partizioni hanno le dimensioni di un'installazione: servono circa 18 GB.
- I dati sulla chiavetta non sono cifrati: chi la trova li può leggere.
- Le scritture non sono ridotte per risparmiare la chiavetta.
- Dischi con settori da 4096 byte non provati come disco di avvio.
- Nessuna chiavetta vera è stata provata.
