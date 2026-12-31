# RustySecurity

Mostra che cosa protegge il computer, che cosa manca ancora, e il [registro delle operazioni](../services/registro-delle-operazioni.md). Le scelte e i motivi sono nella [decisione 0243](../decisions/0243-rustysecurity.md).

![RustySecurity in NOVA OS: le protezioni del computer e il registro delle operazioni, con un accesso non riuscito](../design/prototipo/nova-os-sicurezza.jpg)

*Schermate reali in QEMU, affiancate. A sinistra Secure Boot è attivo, con chiavi di prova. Le operazioni dei giorni precedenti sono di prova.*

## Protezioni

| Voce | Da dove arriva |
|---|---|
| Firewall | Dal servizio dei [permessi](../services/permessi.md): fiducia nella rete in uso e blocchi scelti da un amministratore |
| Sistema | Dal servizio degli [aggiornamenti](../boot/versioni-del-sistema.md): versione in uso e versione pronta |
| Applicazioni | Vale sempre: ogni applicazione è separata dalle altre |
| Disco | Come capire se è cifrato: la finestra non lo riconosce ancora da sola |
| Avvio | Dallo [stato di Secure Boot](../boot/protocollo-di-avvio.md#stato-di-secure-boot) letto all'accensione: protetto, non protetto o sconosciuto |

Applicazioni e Disco descrivono NOVA OS com'è oggi: non misurano nulla. Vanno cambiate insieme a ciò che descrivono. Da qui non si cambia niente: per firewall e permessi ci sono le [Impostazioni](impostazioni.md).

## Consigli

Regole fisse, senza intelligenza artificiale, che guardano le protezioni e, quando il registro è aperto, gli ultimi sette giorni: molte password sbagliate per lo stesso utente, servizi che si interrompono spesso, file rovinati, programmi rifiutati per la firma, versioni pronte o non riuscite. «Mostra nel registro» apre le righe da controllare. Non cambiano nulla da soli. Regole e soglie sono nella [decisione 0358](../decisions/0358-consigli-con-regole-fisse.md).

## Registro

1. Un amministratore apre **Registro** e riscrive la propria password.
2. Compaiono le operazioni, dalla più recente, con l'ora del suo fuso orario. **Mostra altre** aggiunge le precedenti.
3. **Accessi e utenti** mostra solo ciò che riguarda le persone, **Da controllare** ciò che è fallito o vietato.
4. **Cerca nel registro** trova le operazioni con tutte le parole scritte, per esempio un nome, un'operazione o una data come `26/12`. Vale insieme al filtro scelto.
5. Un clic su un'operazione mostra le parole usate nel registro.

- Un utente standard o un ospite legge soltanto che serve un amministratore: il registro contiene i nomi di tutti.
- Anche la lettura resta nel registro, come `registro-letto`.
- Dopo cinque password sbagliate si attende, come per l'accesso.
- Un'operazione che RustySecurity non conosce compare con il suo nome originale: nessuna riga viene nascosta.

## Permessi

RustySecurity non riceve privilegi. Ha quattro canali: identità, firewall in sola lettura, versioni del sistema in sola lettura, e il gestore delle applicazioni, a cui può chiedere soltanto lo stato della rete e di Secure Boot.

Il canale con cui si legge il registro lo consegna il servizio delle identità, dopo la password. Da lì non si può scrivere né eliminare. RustySecurity chiude subito il permesso di gestire gli utenti, che la stessa password darebbe.

## Prove

- **Su Linux:** password sbagliata e troppi tentativi, filtri, ricerca, righe rovinate, registro che cambia file durante la lettura, servizio che si interrompe, testo al 200%.
- **In QEMU, scenario `rustysecurity`:** `mario` guarda le protezioni, sbaglia la password, apre il registro, lo filtra, arriva alla prima operazione e cerca un nome. Poi un consiglio sulle password sbagliate lo porta alle righe giuste. `anna`, che non è un'amministratrice, non può leggerlo: usa la tastiera, il testo grande e il lettore dello schermo. Alla fine Linux controlla che le operazioni passate siano intatte e che la lettura sia registrata. Il disco parte con il solo Limine: l'avvio è «sconosciuto».
- **In QEMU, scenario `rustysecurity-protetto`:** su un disco firmato con chiavi di prova e con Secure Boot attivo, la finestra dice che l'avvio è protetto.

## Limiti attuali

- Lo stato dell'avvio è un'informazione, non una prova: con Secure Boot spento, chi sostituisce il programma di avvio può farlo sembrare attivo.
- Se il computer è partito senza `nova-boot-selector`, lo stato dell'avvio è sconosciuto.
- Il registro resta aperto finché non si chiude la finestra.
- Non si può salvare o stampare il registro.
- Non avvisa da sola: chi vuole sapere deve aprirla.
- Chi modifica il disco da un altro sistema può cambiare il registro senza lasciare tracce.
