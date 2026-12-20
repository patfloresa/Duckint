const root = $('root');
let mode = null, timer = 0;

const close = () => send({ t: 'pop-close' });
// Una vista por modo: recibe el estado que manda Rust y devuelve el contenido de la burbuja.
const views = {};

// --- piezas de las vistas ---
const card = (...kids) => el('div', { class: 'card' }, ...kids);
const closeX = () => button('x', '×', close, { title: 'Cerrar (Esc)' });
const head = (title) => el('div', { class: 'head' }, el('h1', { textContent: title }), closeX());
const actions = (...kids) => el('div', { class: 'actions' }, ...kids);
const password = (placeholder, enter) => el('input', { type: 'password', placeholder, autocomplete: 'off', on: { keydown: onEnter(enter) } });
const textField = (value, placeholder, enter, props = {}) => el('input', { type: 'text', value, placeholder, ...props, spellcheck: false,
  on: { keydown: onEnter(enter), input: () => clearErr() } });
// Contraseña maestra nueva escrita dos veces: ¿coinciden?
const same = (a, b) => {
  const ok = !b || a.value === b.value;
  if (!ok) showErr('Las contraseñas no coinciden');
  return ok;
};
function showErr(m) { const e = $('err'); if (e) { e.textContent = m || ''; report(); } }
const clearErr = () => { if ($('err')?.textContent) showErr(''); };
