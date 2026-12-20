// ---------- paneles que tapan la página ----------
// Uno por archivo en panels/: build() arma el contenido; refresh(), si está, lo pone al día con cada render.
const panels = {};
let panelName = null;

function openPanel(name) {
  if (!panels[name]) return;
  send({ t: 'suggest-hide' });
  panelName = name;
  $('panel').replaceChildren(...panels[name].build().filter(Boolean));
  refreshPanel();
  $('overlay').classList.add('open');
  send({ t: 'panel', open: true });
  const first = $('panel').querySelector('input');
  if (first) setTimeout(() => first.focus(), 30);
}
function closePanel() {
  if (!panelName) return;
  panelName = null;
  $('overlay').classList.remove('open');
  $('panel').replaceChildren();
  send({ t: 'panel', open: false });
}
const refreshPanel = () => panels[panelName]?.refresh?.();
$('overlay').addEventListener('mousedown', (e) => { if (e.target === $('overlay')) closePanel(); });

// --- piezas de los paneles ---
const phead = (title, ...extra) => el('div', { class: 'phead' }, el('h2', { textContent: title }), ...extra, btn('Cerrar', closePanel));
const h3 = (text) => el('h3', { textContent: text });
const note = (text) => el('p', { textContent: text, style: 'margin-top:6px' });
const sub = (text) => el('div', { class: 'sub', textContent: text });
const row = (label, control) => el('div', { class: 'row' }, el('label', { textContent: label }), control);
const input = (placeholder, props = {}) => el('input', { class: 'full', placeholder, ...props });
const listBox = (id, ...items) => el('ul', { class: 'list', id }, ...items);
const emptyItem = (text) => el('li', {}, el('span', { class: 'sub', textContent: text }));
// Filas de una lista, o un texto si no hay ninguna.
const fillList = (id, items, view, empty) => $(id)?.replaceChildren(...(items.length ? items.map(view) : [emptyItem(empty)]));
// Clic dentro de una fila que también responde al clic.
const inner = (fn) => (e) => { e.stopPropagation(); fn(); };
// Botones de los que se elige uno. Cada opción: [id, texto].
function choice(options, get, set) {
  const box = el('div', { class: 'opts' });
  const draw = () => box.replaceChildren(...options.map(([id, text]) =>
    button('opt' + (get() === id ? ' on' : ''), text, () => { set(id); draw(); })));
  draw();
  return box;
}
function showErr(msg) { const e = $('err'); if (e) e.textContent = msg || ''; }
