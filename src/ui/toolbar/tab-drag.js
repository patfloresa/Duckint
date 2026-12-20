// ---------- arrastrar pestañas para reordenarlas ----------
// La pestaña sigue al cursor (transform) y las vecinas se corren animadas para dejarle el hueco.
// El DOM no cambia hasta soltar: entonces la pestaña se desliza a su lugar y se avisa la posición final.
let drag = null, settling = false;
function startTabDrag(e, id) {
  drag = { id, node: e.currentTarget, startX: e.clientX, startY: e.clientY, active: false, to: -1, out: false };
}
// ¿El puntero salió de la franja de pestañas lo bastante como para sacar la pestaña a otra ventana?
// Mientras se arrastra, la barra sigue recibiendo el mouse aunque esté fuera de la ventana.
function outsideStrip(e) {
  const s = $('tabs').getBoundingClientRect();
  return e.clientY > s.bottom + 40 || e.clientY < -30 || e.clientX < -30 || e.clientX > innerWidth + 30;
}
// Punto del mouse en píxeles físicos desde la esquina de la ventana (la barra empieza ahí).
const physical = (e) => ({ x: e.clientX * devicePixelRatio, y: e.clientY * devicePixelRatio });
// Afuera: Rust le avisa a la ventana bajo el cursor que muestre dónde entraría la pestaña.
function tellOver(e) {
  const now = performance.now();
  if (now - (drag.toldAt || 0) < 30) return;
  drag.toldAt = now;
  send({ t: 'tear-over', ...physical(e) });
}
function beginDrag() {
  const tabs = [...$('tabs').querySelectorAll('.tab')];
  drag.tabs = tabs;
  drag.from = drag.to = tabs.indexOf(drag.node);
  drag.rects = tabs.map((t) => t.getBoundingClientRect());
  const r = drag.rects[drag.from];
  drag.gap = tabs.length > 1 ? Math.max(0, (drag.rects[1].left - drag.rects[0].right)) : 0;
  drag.slot = r.width + drag.gap; // lo que se corre cada vecina
  drag.minDx = drag.rects[0].left - r.left;
  drag.maxDx = drag.rects[tabs.length - 1].right - r.right;
  for (const t of tabs) if (t !== drag.node) t.classList.add('shifting');
  drag.node.classList.add('dragging');
  document.body.classList.add('tabdrag');
  drag.active = true;
}
// Desplazamiento de la pestaña arrastrada para quedar en el lugar `to`.
function slotOffset(to) {
  const { from, rects, gap } = drag;
  let off = 0;
  if (to > from) for (let k = from + 1; k <= to; k++) off += rects[k].width + gap;
  else for (let k = to; k < from; k++) off -= rects[k].width + gap;
  return off;
}
document.addEventListener('mousemove', (e) => {
  if (!drag) return;
  if (!drag.node.isConnected) drag.node = document.getElementById('tab-' + drag.id); // la barra se redibujó al seleccionar
  if (!drag.node) { drag = null; return; }
  if (!drag.active) {
    // umbral: un clic no es arrastre
    if (Math.abs(e.clientX - drag.startX) < 6 && Math.abs(e.clientY - drag.startY) < 6) return;
    beginDrag();
  }
  const out = outsideStrip(e);
  if (out !== drag.out) {
    drag.out = out;
    drag.toldAt = 0; // al entrar y al salir se avisa siempre
    tellOver(e);
    drag.node.classList.toggle('tearing', out);
    if (out) { // las vecinas vuelven a su lugar: la pestaña se va de esta ventana
      drag.to = drag.from;
      drag.tabs.forEach((t) => { if (t !== drag.node) t.style.transform = ''; });
    } else {
      drag.to = -1; // se recalcula abajo
    }
  }
  if (out) return tellOver(e);
  const dx = Math.min(drag.maxDx, Math.max(drag.minDx, e.clientX - drag.startX));
  drag.node.style.transform = `translateX(${dx}px)`;
  // Lugar nuevo: cuántas vecinas quedaron con su centro a la izquierda del centro de la arrastrada.
  const r = drag.rects[drag.from];
  const center = r.left + r.width / 2 + dx;
  let to = 0;
  // En el tope (dx limitado) los centros coinciden: hacia la derecha cuenta el empate, hacia la izquierda no.
  drag.rects.forEach((q, k) => {
    const c = q.left + q.width / 2;
    if (k > drag.from ? c <= center : k < drag.from && c < center) to++;
  });
  if (to !== drag.to) {
    drag.to = to;
    drag.tabs.forEach((t, k) => {
      if (k === drag.from) return;
      const shift = drag.from < k && k <= to ? -drag.slot : to <= k && k < drag.from ? drag.slot : 0;
      t.style.transform = shift ? `translateX(${shift}px)` : '';
    });
  }
});
document.addEventListener('mouseup', (e) => {
  if (!drag) return;
  const d = drag; drag = null;
  document.body.classList.remove('tabdrag');
  if (!d.active) return flushRender();
  if (d.out) {
    // Soltada fuera: a la ventana que esté bajo el cursor, o a una nueva en ese punto.
    for (const t of d.tabs) { t.classList.remove('shifting', 'dragging', 'tearing'); t.style.transform = ''; }
    send({ t: 'tear-tab', id: d.id, ...physical(e) });
    flushRender();
    return;
  }
  // La pestaña se desliza a su hueco; recién entonces se reordena el DOM y se avisa.
  d.node.classList.remove('dragging');
  d.node.classList.add('settling');
  drag = d; // slotOffset usa el estado del arrastre
  const off = slotOffset(d.to);
  drag = null;
  d.node.style.transform = `translateX(${off}px)`;
  settling = true;
  setTimeout(() => {
    settling = false;
    const box = $('tabs');
    for (const t of d.tabs) { t.classList.remove('shifting', 'settling'); t.style.transform = ''; }
    if (d.to !== d.from) {
      const others = d.tabs.filter((t) => t !== d.node);
      if (d.node.isConnected) box.insertBefore(d.node, others[d.to] || $('newtab'));
      send({ t: 'move-tab', id: d.id, to: d.to });
    }
    flushRender();
  }, 140);
});
