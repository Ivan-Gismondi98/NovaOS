const sheet = document.querySelector("#foglio");
const pen = sheet.getContext("2d");
let last = null;

function clear() {
  sheet.width = sheet.clientWidth;
  sheet.height = sheet.clientHeight;
}

function place(event) {
  const box = sheet.getBoundingClientRect();
  return [event.clientX - box.left, event.clientY - box.top];
}

sheet.addEventListener("mousedown", (event) => { last = place(event); });
addEventListener("mouseup", () => { last = null; });
sheet.addEventListener("mousemove", (event) => {
  if (!last) return;
  const next = place(event);
  pen.strokeStyle = `hsl(${(next[0] / sheet.width) * 360} 80% 50%)`;
  pen.lineWidth = 5;
  pen.lineCap = "round";
  pen.beginPath();
  pen.moveTo(...last);
  pen.lineTo(...next);
  pen.stroke();
  last = next;
});
document.querySelector("#cancella").addEventListener("click", clear);
clear();
