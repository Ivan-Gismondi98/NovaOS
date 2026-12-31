# Icone

Ottantaquattro icone originali in SVG, più 26 varianti per le dimensioni ridotte, secondo le [linee guida delle icone](../NOVA_ICON_GUIDELINES.md).

| Cartella | File | Griglia | Stile |
|---|---|---|---|
| `sistema/` | 52 | 20 | A tratto, colore ereditato con `currentColor` |
| `sistema-16/` | 22 | 16 | Varianti semplificate per 16 px, colore ereditato |
| `applicazioni/` | 20 | 64 | A colori |
| `applicazioni-24/` | 4 | 24 | Varianti con meno dettagli e contorno più scuro |
| `luoghi/` | 12 | 64 | Cartelle e documenti; i colori delle cartelle cambiano con il tema |

![Panoramica delle icone](panoramica.png)

La panoramica non comprende ancora `keyboard`, `intelligence`, `card`, `assistant`, `disks`, `screenshot`, `applications` e `trash-full`.

Un'icona descrive una funzione prevista e non indica che la funzione esista.

## Scegliere la variante

Le varianti hanno lo stesso nome dell'icona principale.

- **Sistema:** fino a 16 px fisici si usa `sistema-16/`, se il file esiste; altrimenti `sistema/`.
- **Applicazioni:** fino a 24 px fisici si usa `applicazioni-24/`, se il file esiste; altrimenti `applicazioni/`.

Conta la dimensione in pixel fisici: un'icona da 16 px logici su uno schermo al 200% occupa 32 px e usa il disegno principale.

![Confronto alle dimensioni ridotte](panoramica-piccole.png)

Nella panoramica ogni disegno compare a grandezza reale e ingrandito senza interpolazione. Store, Cestino ed Editor di testo a 24 px hanno un contorno con contrasto di 3,6:1 sul fondo di NOVA Pure, 4,3:1 su Cosmic e 3,9:1 su Deep Blue.

La VPN è rappresentata da una chiave, per distinguerla dallo scudo della protezione.

## Da rifinire

- Lo stato "Bluetooth disattivato" usa una × a 16 px e una barra alle altre dimensioni: a 16 px la barra copriva il simbolo.
- `file`, `file-text` e `file-image` hanno ancora un contorno tenue a 24 px sui fondi chiari.
