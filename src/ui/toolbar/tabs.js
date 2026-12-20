// ---------- franja de pestañas ----------
let lastTabCount = 0, seenTabs = null;
const born = new Map(); // id de pestaña nueva -> cuándo apareció
const ENTER_MS = 200;
// Milisegundos desde que apareció la pestaña si su animación de entrada sigue en curso; si no, -1.
const entering = (id) => { const ms = performance.now() - born.get(id); return ms < ENTER_MS ? ms : -1; };

function trackNewTabs() {
  const now = performance.now();
  if (seenTabs) for (const t of S.tabs) if (!seenTabs.has(t.id) && !born.has(t.id)) born.set(t.id, now);
  for (const [id, b] of born) if (now - b > 1000) born.delete(id);
  seenTabs = new Set(S.tabs.map((t) => t.id)); // las que no estaban entran con animación
}

const isBlank = (t) => !t.url || t.url === 'about:blank';
const tabIcon = (t) => {
  if (t.loading) return el('span', { class: 'dot' });
  if (t.pinned && !t.icon) return el('span', { textContent: '📌' });
  return isBlank(t) ? null : favicon(t.icon, t.url);
};
const tabHint = (t) => (t.title || t.url)
  + (t.suspended ? '\n(suspendida: libera RAM, se recarga al abrirla)' : '')
  + '\nClic derecho: ' + (t.pinned ? 'soltar' : 'fijar (nunca se suspende)');

function tabView(t) {
  const ms = entering(t.id), close = () => send({ t: 'close-tab', id: t.id });
  const states = { active: t.active, pinned: t.pinned, suspended: t.suspended, enter: ms >= 0 };
  return el('div', {
    id: 'tab-' + t.id,
    class: ['tab', ...Object.keys(states).filter((k) => states[k])].join(' '),
    // La franja se rehace seguido: con un retraso negativo la animación sigue donde iba en vez de reiniciarse.
    style: ms >= 0 ? 'animation-delay:-' + Math.round(ms) + 'ms' : '',
    title: tabHint(t),
    on: {
      mousedown: (e) => {
        if (e.button === 1) { e.preventDefault(); close(); }
        else if (e.button === 0 && !e.target.closest('.x')) { send({ t: 'select-tab', id: t.id }); startTabDrag(e, t.id); }
      },
      contextmenu: (e) => { e.preventDefault(); send({ t: 'pin-tab', id: t.id }); },
    },
  },
  tabIcon(t),
  t.pinned ? null : el('span', { class: 't', textContent: t.title || (isBlank(t) ? 'Nueva pestaña' : t.url) }),
  el('button', { class: 'x', textContent: '×', title: 'Cerrar (Ctrl+W)', on: { mousedown: (e) => { e.stopPropagation(); close(); } } }));
}

// mousedown (como las pestañas): la franja se rehace seguido y un click podía perderse entre bajar y soltar.
const newTabButton = () => el('button', { id: 'newtab', textContent: '+', title: 'Nueva pestaña (Ctrl+T)',
  on: { mousedown: (e) => { if (e.button === 0) send({ t: 'new-tab' }); } } });

function renderTabs(active, switched) {
  trackNewTabs();
  $('tabs').replaceChildren(...S.tabs.map(tabView), newTabButton(), el('div', { class: 'drag' }));
  // Pestaña activa siempre a la vista: con la franja llena, una nueva quedaba fuera (al final).
  if (active && (switched || S.tabs.length !== lastTabCount)) {
    $('tab-' + active.id).scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }
  lastTabCount = S.tabs.length;
}
