panels.history = {
  build() {
    let timer = 0;
    const q = input('Buscar en el historial', { on: { input: () => {
      clearTimeout(timer);
      timer = setTimeout(() => send({ t: 'history-query', q: q.value }), 180);
    } } });
    send({ t: 'history-query', q: '' });
    return [
      phead('Historial', link('Borrar todo', () => { if (confirm('¿Borrar todo el historial?')) send({ t: 'history-clear' }); })),
      q, el('div', { id: 'hist' }, el('p', { textContent: 'Cargando…' })),
    ];
  },
};

// Días entre una fecha y hoy, por calendario.
const daysAgo = (d) => {
  const day = (x) => new Date(x.getFullYear(), x.getMonth(), x.getDate());
  return Math.round((day(new Date()) - day(d)) / 86400000);
};
const dayName = (d) => ['Hoy', 'Ayer'][daysAgo(d)]
  ?? d.toLocaleDateString('es-CL', { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' });

function visitRow({ url, title, count }, date) {
  const li = el('li', { class: 'click', title: url + (count > 1 ? '\nVisitas: ' + count : ''), on: {
    click: () => { send({ t: 'open-url', url }); closePanel(); },
    auxclick: (e) => { if (e.button === 1) send({ t: 'open-url', url, newTab: true }); },
  } },
  el('span', { class: 'time', textContent: date.toLocaleTimeString('es-CL', { hour: '2-digit', minute: '2-digit' }) }),
  el('div', { class: 'info' }, el('div', { textContent: title || url }), sub(url)),
  button('del', '×', inner(() => { send({ t: 'history-remove', url }); li.remove(); }), { title: 'Quitar del historial' }));
  return li;
}

// Una lista por día; las visitas vienen de la más reciente a la más antigua.
function showHistory(items) {
  const box = $('hist'); if (!box) return;
  if (!items.length) return box.replaceChildren(el('p', { textContent: 'Sin resultados.', style: 'margin-top:12px' }));
  const out = []; let lastDay = '';
  for (const it of items) {
    const date = new Date(it.ts * 1000), day = dayName(date);
    if (day !== lastDay) { lastDay = day; out.push(el('div', { class: 'day', textContent: day }), el('ul', { class: 'list' })); }
    out[out.length - 1].append(visitRow(it, date));
  }
  box.replaceChildren(...out);
}
