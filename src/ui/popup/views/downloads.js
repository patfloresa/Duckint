const fmtSize = (b) => {
  if (!(b > 0)) return '—';
  const u = ['B', 'KB', 'MB', 'GB', 'TB']; let i = 0;
  while (b >= 1024 && i < u.length - 1) { b /= 1024; i++; }
  return (i ? b.toFixed(1) : b) + ' ' + u[i];
};
const percent = (d) => d.total > 0 ? Math.min(100, Math.round(d.received * 100 / d.total)) : null;
const progress = (d) => ' · ' + fmtSize(d.received) + (d.total > 0 ? ' de ' + fmtSize(d.total) + ' · ' + percent(d) + '%' : '');

// Por estado: texto y botones. `live`: muestra la barra de avance.
const cancelLink = (d) => link('Cancelar', () => send({ t: 'dl-cancel', id: d.id }));
const retryLink = (d) => link('Reintentar', () => { send({ t: 'open-url', url: d.url, newTab: true }); close(); });
const DL_STATES = {
  progress: { live: true, text: (d) => 'Descargando' + progress(d), acts: (d) => [link('Pausar', () => send({ t: 'dl-pause', id: d.id })), cancelLink(d)] },
  paused: { live: true, text: (d) => 'En pausa' + progress(d), acts: (d) => [link('Reanudar', () => send({ t: 'dl-resume', id: d.id })), cancelLink(d)] },
  done: { text: (d) => 'Completada · ' + fmtSize(d.total || d.received),
    acts: (d) => [link('Abrir', () => send({ t: 'dl-open', id: d.id })), link('Mostrar en carpeta', () => send({ t: 'dl-folder', id: d.id }))] },
  failed: { text: () => 'Falló o se interrumpió', acts: (d) => [retryLink(d)] },
  canceled: { text: () => 'Cancelada', acts: (d) => [retryLink(d)] },
};

const downloadItem = (d) => {
  const { live, text, acts } = DL_STATES[d.state];
  return el('div', { class: 'dli' },
    el('div', { class: 'info' },
      el('div', { class: 'nm', textContent: d.name, title: d.path }),
      el('div', { class: 'st', textContent: text(d) }),
      live ? el('div', { class: 'prog' }, el('i', { style: 'width:' + (percent(d) ?? 30) + '%' })) : null,
      el('div', { class: 'acts' }, ...acts(d))),
    button('x', '×', () => send({ t: 'dl-remove', id: d.id }), { title: 'Quitar de la lista' }));
};

views.downloads = ({ downloads = [] }) => el('div', {},
  el('div', { class: 'dlhead' }, el('h1', { textContent: 'Descargas' }),
    link('Abrir carpeta', () => send({ t: 'dl-dir' })),
    downloads.length ? link('Limpiar lista', () => send({ t: 'dl-clear' })) : null,
    closeX()),
  downloads.length ? el('div', { class: 'dllist' }, ...downloads.map(downloadItem)) : el('div', { class: 'dlempty', textContent: 'No hay descargas.' }));
