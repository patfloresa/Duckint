// Rust pone la burbuja del alto que se le informa, y recién ahí la muestra.
let lastH = 0;
const height = () => Math.ceil(root.getBoundingClientRect().height);
function report() {
  // setTimeout y no requestAnimationFrame: la burbuja está oculta y rAF no corre en vistas ocultas.
  setTimeout(() => { lastH = height(); send({ t: 'pop-size', h: lastH }); }, 0);
}
// La primera medida se toma con la burbuja oculta y puede quedar corta (la fuente todavía no
// carga, un texto cambia de línea…): si el contenido cambia de alto se vuelve a informar.
new ResizeObserver(() => {
  const h = height();
  if (mode && h !== lastH) { lastH = h; send({ t: 'pop-size', h }); }
}).observe(root);
