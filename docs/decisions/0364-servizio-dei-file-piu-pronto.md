# 0364 — Il servizio dei file serve solo chi chiede e ricorda ciò che ha appena letto

- **Stato:** Da rivedere: scelta di Claude durante la misura dell'avvio di Brave
- **Data:** 31 dicembre 2026
- **Approvata da:** In attesa
- **Riferimenti:** [servizio dei file](../storage/servizio-dei-file.md), [Brave](0338-brave.md), [attese del disco](0361-attese-del-disco-nei-programmi-linux.md)

## Contesto

La prima apertura di un sito in Brave richiede diversi secondi. In QEMU, una volta avviato Brave, la prima pagina di un sito semplice arriva in 1,4 secondi: il tempo passa soprattutto prima, mentre partono i suoi processi. Ognuno apre un centinaio di librerie, cioè centinaia di richieste brevi al servizio dei file. Tre cause le rallentavano:

- a ogni giro il servizio chiedeva a tutti i canali se avessero un messaggio, anche a quelli fermi. Con Brave aperto sono 68, e nei momenti di punta queste domande occupavano circa metà del tempo;
- ogni lettura arrivava al disco, anche se la stessa parte era appena stata letta per un altro processo;
- ogni richiesta di rendere permanenti i dati arrivava al disco, anche se nulla era cambiato dall'ultima. Mentre il disco la esegue, il servizio non risponde a nessuno.

## Alternative

| Alternativa | Motivo |
|---|---|
| **Servire il canale indicato dal kernel, a turno** | Il kernel sa già chi è pronto. Il lavoro del servizio non dipende più da quanti sono fermi |
| **Ricordare 4 MiB di parti lette di recente** | Con le letture vere dell'avvio di Brave ne evita il 63%. Con 8 MiB si arriva al 66%, con 16 al 74%: non vale il quadruplo della memoria per ogni volume |
| Mettere in comune tra i processi anche le librerie piccole, come già quelle grandi | Ogni contenuto passa da un processo all'altro con un proprio handle, e sono molte. Servirebbe solo ai programmi per Linux |
| Ricordare anche le scritture, e portarle al disco dopo | Cambierebbe ciò che si perde con uno spegnimento improvviso |

## Decisione

- Dopo ogni richiesta il canale servito passa in fondo: nessuno può bloccare gli altri, come prima.
- `RecentDisk`, in `storage/nova-file-server`, sta tra il filesystem e il disco, dopo il controllo delle impronte e la decifratura.
- Le scritture arrivano subito al disco, e aggiornano ciò che si ricorda. Se una scrittura non riesce, quella parte si dimentica.
- Un salvataggio vale per tutti i client. Se dopo l'ultimo non è cambiato nulla, il servizio risponde subito.
- Le letture oltre 128 KiB non si ricordano: toglierebbero posto alle altre.

## Conseguenze

- Vale per tutti i programmi, non solo per Brave.
- La memoria di ogni volume in uso passa da un massimo di 12 a uno di 16 MB. Si occupa solo se serve.
- Per 4 MiB il contenuto di un volume cifrato resta in chiaro nella memoria del servizio, che lo vedeva già mentre lo leggeva. Il kernel la azzera quando il servizio termina.

## Verifica

- Prove su Linux: letture e scritture casuali, anche non riuscite, danno sempre il contenuto del disco; la memoria ha un limite.
- Brave in QEMU, senza KVM, dall'accensione di NOVA OS:

| | Prima | Dopo |
|---|---:|---:|
| Primo collegamento interno di Brave | 36,3 s | 26,9 s |
| Il processo della rete comincia a rispondere | 59,0 s | 40,7 s |

- È il valore centrale di tre avvii per versione, alternati. Il secondo tempo varia da 56 a 63 secondi prima, da 39 a 41 dopo.
- Evitare i salvataggi inutili non cambia questi tempi, tra 40 e 44 secondi: qui il disco è simulato e li esegue in fretta. Nei primi 80 secondi di Brave ne evita però 346 su 614, e su un disco vero ognuno può durare di più.
- Con la virtualizzazione i tempi sono più brevi e il vantaggio può essere diverso. Non è ancora stato provato su un computer con KVM.
