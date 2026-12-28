// Il titolo dice alla prova che cosa è successo.
"use strict";
const numeri = Array.from({ length: 10 }, (_, indice) => indice ** 2);
document.getElementById("scritto").textContent = `Scritto da JavaScript: ${numeri.join(" ")}`;

document.getElementById("bottone").addEventListener("click", () => {
  document.title = "Bottone premuto";
});
document.getElementById("campo").addEventListener("input", (evento) => {
  document.title = `Testo: ${evento.target.value}`;
});
addEventListener("scroll", () => {
  document.title = `Scorrimento: ${scrollY > 0}`;
});
// Una risorsa che il browser rifiuta. Il titolo resta: lo cambia solo se arriva qualcosa.
fetch("rifiutata.txt").then(() => {
  document.title = "Risorsa rifiutata arrivata";
}, () => {});
