# Sicurezza

NOVA OS è nelle prime fasi di sviluppo: non esistono versioni pubblicate né software da supportare con aggiornamenti di sicurezza. Questo documento riguarda il lavoro nel repository.

## Segnalare una vulnerabilità

Il canale riservato non è ancora stato definito (A-05 nel [registro delle decisioni](docs/decisions/README.md)). Fino ad allora si prega di non pubblicare dettagli sensibili in issue o pull request.

Canale, tempi e responsabilità saranno stabiliti prima di una distribuzione pubblica, come richiesto dalla REV11.

## Segreti

- Password, token, chiavi private e credenziali non entrano nel repository, nei log o negli artefatti.
- `.gitignore` esclude i file `.env`, ma non sostituisce il controllo delle modifiche prima del commit.
- Un segreto pubblicato per errore va revocato subito: rimuoverlo dalla cronologia non basta.

## Ambienti di test

- I primi test si svolgono solo in QEMU, con immagini disco create per lo scopo.
- Script e test non accedono a dischi, partizioni, bootloader o firmware del computer reale.
- Le protezioni non si disattivano per far passare un test.
- Le operazioni amministrative richiedono l'autorizzazione del responsabile del progetto.

## Dipendenze e strumenti

- Si usano fonti ufficiali e versioni fissate.
- Uno script remoto si esegue solo dopo averne esaminato provenienza e contenuto.
- Ogni componente viene registrato nell'[inventario delle licenze](LICENSES/README.md).

## Codice

- Ogni blocco `unsafe` è circoscritto e accompagnato da un commento che spiega perché è corretto.
- Gli input che attraversano un confine di privilegio vengono sempre validati.
- Per la crittografia si usano librerie mature: niente algoritmi o protocolli propri.
- Avvio, kernel, autorizzazioni, crittografia e aggiornamenti richiedono una revisione più approfondita.

Rust riduce alcune classi di errori di memoria, ma non sostituisce revisione, test e analisi delle dipendenze.
