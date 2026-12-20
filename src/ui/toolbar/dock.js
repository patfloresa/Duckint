// ---------- recibir una pestaña arrastrada desde otra ventana ----------
// Lugar que le toca en esa `x`: después de las pestañas cuyo centro quedó a la izquierda.
const tabNodes = () => [...$('tabs').querySelectorAll('.tab')];
const dockIndex = (x) => tabNodes().filter((t) => { const r = t.getBoundingClientRect(); return r.left + r.width / 2 < x; }).length;

// Marca dónde entraría (null: se fue).
function dockHint(x) {
  $('tabs').querySelector('.dockhere')?.classList.remove('dockhere');
  if (x !== null) (tabNodes()[dockIndex(x)] || $('newtab')).classList.add('dockhere');
}
function dock(id, x) {
  dockHint(null);
  send({ t: 'dock-tab', id, to: dockIndex(x) });
}
