# Studio su Servo

Prima prova di Servo, il motore scelto per NOVA Browser nella decisione [0089](../decisions/0089-motore-e-nome-del-browser.md), del 28 dicembre 2026. È uno studio: Servo non fa parte di NOVA OS. Come portarlo nel sistema è una proposta da approvare, la [0229](../decisions/0229-servo-in-nova-os.md).

## Risultato

Servo 0.9.0, compilato per Linux e mai modificato, ha mostrato una pagina dentro NOVA OS, in QEMU. Lo esegue il traduttore dei [programmi per Linux](../compat/programmi-linux.md), in un'applicazione isolata, senza finestra: l'immagine della pagina finisce in un file.

![Pagina di prova disegnata da Servo dentro NOVA OS: intestazione, data in italiano e tre riquadri con testo e pulsanti](servo-in-nova-os.jpg)

*Immagine prodotta da Servo in NOVA OS, in QEMU. La pagina usa griglie, sfumature, ombre, lettere accentate e JavaScript, che crea i riquadri e scrive la data.*

## Siti veri, su Linux

![Sei siti aperti da Servo: PyPI, Node.js, RubyGems, crates.io, GitHub e pub.dev](servo-siti-veri.jpg)

*Servo su Linux, stesso programma. Da NOVA OS nessun sito vero è stato aperto.*

| Sito | Pagina pronta | Esito |
|---|---|---|
| pypi.org | 1,3 s | Corretto |
| rubygems.org | 0,9 s | Corretto |
| pub.dev | 1,1 s | Corretto |
| nodejs.org | 1,5 s | Usabile: il titolo è coperto da un riquadro scuro, mancano alcuni simboli |
| crates.io | 0,7 s | Usabile, ma alcuni simboli sono quadrati pieni e parte del contenuto manca: usa `IntersectionObserver`, che in questa versione non è attivo |
| github.com | 3,5 s | Non valutabile: la rete delle prove non raggiunge il server dei suoi stili |

Sono sei pagine iniziali, senza accessi, video o moduli: non bastano per dichiarare Servo pronto.

## Misure

| Aspetto | Valore |
|---|---|
| Compilazione | Circa 30 minuti con quattro processori. SpiderMonkey, in C++, si compila dai sorgenti |
| Programma | 109 MB, senza simboli |
| Librerie di sistema usate | 220 MB, quasi tutti di Mesa e LLVM, che disegnano senza scheda grafica |
| Memoria su Linux | 258 MB |
| Memoria in NOVA OS | Tra 440 e 500 MiB: le librerie si copiano in memoria per intero. Oggi un programma Linux ne può usare 64 |
| Thread | 46 |
| Tempi in NOVA OS | Contesto grafico pronto dopo 8 secondi, pagina caricata dopo 12, prima immagine della pagina dopo circa 37: Mesa prepara in quel momento i programmi con cui disegna. Su Linux lo stesso disegno richiede 1,2 secondi la prima volta. QEMU qui simula il processore, e su un computer vero NOVA OS non è stato misurato |
| Dipendenze | 539 librerie Rust. Quasi tutte MIT, Apache 2.0, BSD o MPL 2.0 |

JavaScript funziona senza il compilatore al volo, cioè senza memoria che il programma può scrivere e poi eseguire. È più lento, ma toglie agli attacchi uno dei loro strumenti più usati.

## Che cosa ha rivelato

- Il traduttore perdeva un avviso: `eventfd` scritto due volte senza letture, con `EPOLLET`, risvegliava il programma una volta sola. Servo restava fermo in metà degli avvii. È corretto, e lo prova lo scenario `linux-rete`.
- Il canale con cui Servo parla tra processi diversi usa messaggi e file inviati attraverso `socketpair`, che il traduttore non offre. Nella prova si usa la variante in un solo processo.
- Servo chiede anche `memfd_create`, `clone3`, `fallocate`, `fstatfs`, `link`, `sysinfo` e `getrusage`, che mancano; prosegue lo stesso.

## Limiti della prova

- Nessuna finestra, nessun clic, nessuna rete da dentro NOVA OS.
- La memoria concessa e il disco dello scenario erano più grandi del normale, solo per la prova.
- Il programma di prova non è nel repository: aggiungere Servo alle dipendenze spetta all'approvazione della proposta.
