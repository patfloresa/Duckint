// Ayudas comunes de la barra y la burbuja.
const $ = (id) => document.getElementById(id);

// Mensaje para Rust: un objeto con `t` (el nombre) y sus datos. Los que existen están en src/messages/ui.rs.
const send = (m) => window.ipc.postMessage(JSON.stringify(m));

// Crea un elemento: propiedades del DOM, `class`, `on` (eventos) e hijos (los null se saltan).
const el = (tag, props = {}, ...kids) => {
  const n = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === 'on') for (const [ev, fn] of Object.entries(v)) n.addEventListener(ev, fn);
    else if (k === 'class') n.className = v;
    else n[k] = v;
  }
  for (const kid of kids) if (kid != null) n.append(kid);
  return n;
};

const button = (cls, text, click, props = {}) => el('button', { class: cls, textContent: text, ...props, on: { click } });
const btn = (text, click, cls = '') => button(('btn ' + cls).trim(), text, click);
const link = (text, click) => button('link', text, click);
const onEnter = (fn) => (e) => { if (e.key === 'Enter') fn(e); };
const errBox = () => el('div', { class: 'err', id: 'err' });
