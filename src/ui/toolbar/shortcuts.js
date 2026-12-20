// ---------- atajos con el foco en la barra (en la página los maneja src/keys.rs) ----------
// `shift` sin indicar: da lo mismo si está apretada.
const CTRL_KEYS = [
  { key: 't', shift: false, run: () => send({ t: 'new-tab' }) },
  { key: 't', shift: true, run: () => send({ t: 'reopen-tab' }) },
  { key: 'w', run: () => send({ t: 'key', k: 'w' }) },
  { key: 'l', run: () => addr.focus() },
  { key: 'h', run: () => openPanel('history') },
  { key: 'j', run: () => { closePanel(); send({ t: 'open-panel', name: 'downloads' }); } },
  { key: 'f', shift: false, run: () => send({ t: 'find-open' }) },
  { key: 'n', shift: true, run: () => send({ t: 'private' }) },
];
const ZOOM_KEYS = { '+': 1, '=': 1, '-': -1, 0: 0 };

document.addEventListener('keydown', (e) => {
  const run = (fn) => { e.preventDefault(); fn(); };
  if (e.key === 'Escape') closePanel();
  if (e.key === 'F5') run(() => send({ t: 'reload' }));
  if (!e.ctrlKey) return;
  const hit = CTRL_KEYS.find((s) => s.key === (e.key || '').toLowerCase() && (s.shift ?? e.shiftKey) === e.shiftKey);
  if (hit) run(hit.run);
  // Zoom de la página con el foco en la barra (en la página lo maneja WebView2).
  if (!e.altKey && e.key in ZOOM_KEYS && e.target !== addr) run(() => send({ t: 'zoom-step', d: ZOOM_KEYS[e.key] }));
});
