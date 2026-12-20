// ---------- barra de direcciones y sugerencias ----------
const addr = $('addr');
let editingAddr = false, sug = [], sel = 0;
// Lo escrito sin confirmar, por pestaña: se conserva al cambiar de pestaña.
const drafts = new Map();
const activeId = () => { const t = activeTab(); return t ? t.id : null; };
const hideSug = () => { sug = []; sel = 0; send({ t: 'suggest-hide' }); };

function renderAddress(active, switched) {
  $('loadbar').classList.toggle('on', !!(active && active.loading && S.url));
  for (const id of drafts.keys()) if (!S.tabs.some((t) => t.id === id)) drafts.delete(id);
  if (!editingAddr || switched) addr.value = (active && drafts.get(active.id)) ?? S.url;
}

addr.addEventListener('focus', () => { editingAddr = true; addr.select(); });
addr.addEventListener('blur', () => { editingAddr = false; setTimeout(hideSug, 150); render(); });
addr.addEventListener('input', () => {
  const id = activeId();
  if (id !== null) {
    if (addr.value === '' || addr.value === S.url) drafts.delete(id); else drafts.set(id, addr.value);
  }
  const r = addr.getBoundingClientRect();
  send({ t: 'suggest', q: addr.value, x: r.left, w: Math.max(r.width, 320) });
});

const moveSel = (e, step) => {
  if (!sug.length) return;
  e.preventDefault();
  sel = (sel + step + sug.length) % sug.length;
  send({ t: 'suggest-sel', sel });
};
const ADDR_KEYS = {
  ArrowDown: (e) => moveSel(e, 1),
  ArrowUp: (e) => moveSel(e, -1),
  Enter: () => {
    const typed = addr.value.trim();
    if (!typed) return;
    const url = sug.length ? sug[sel].url : typed;
    hideSug();
    drafts.delete(activeId());
    send({ t: 'navigate', url });
    addr.blur();
  },
  Escape: () => { hideSug(); drafts.delete(activeId()); addr.value = S.url; addr.blur(); },
};
addr.addEventListener('keydown', (e) => ADDR_KEYS[e.key]?.(e));
