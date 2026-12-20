// ---------- barra de marcadores: carpetas primero (📁 ▾), luego los marcadores sueltos ----------
const leftOf = (e) => e.currentTarget.getBoundingClientRect().left;

function folderButton(name) {
  const n = S.bookmarks.filter((b) => b.folder === name).length;
  const open = (e) => send({ t: 'folder-open', name, x: leftOf(e) });
  return el('button', {
    class: 'fold', title: name + ' · ' + n + (n === 1 ? ' marcador' : ' marcadores'),
    // Sin toolbar-click: el segundo clic cierra la carpeta en vez de reabrirla.
    on: { mousedown: (e) => e.stopPropagation(), click: open, contextmenu: (e) => { e.preventDefault(); open(e); } },
  }, el('span', { class: 'ficon', textContent: '📁' }), el('span', { class: 'fname', textContent: name }), el('span', { class: 'fcaret', textContent: '▾' }));
}

const bookmarkButton = (b) => el('button', {
  title: b.url + '\nClic derecho: editar',
  on: {
    click: () => send({ t: 'open-url', url: b.url }),
    auxclick: (e) => { if (e.button === 1) send({ t: 'open-url', url: b.url, newTab: true }); },
    // Clic derecho: burbuja de edición justo debajo de este marcador.
    contextmenu: (e) => { e.preventDefault(); send({ t: 'bm-edit-open', url: b.url, x: leftOf(e) }); },
  },
}, favicon(b.icon, b.url), el('span', { textContent: b.title || b.url, style: 'overflow:hidden;text-overflow:ellipsis' }));

let lastBmKey = null;
function renderBookmarkBar() {
  // Solo se rehace si cambiaron: rehacerla entre el mousedown y el mouseup de un clic (p. ej. al
  // perder el foco la barra de direcciones) cambia el botón bajo el mouse y el clic se perdía.
  const key = JSON.stringify([S.folders, S.bookmarks]);
  if (key === lastBmKey) return;
  lastBmKey = key;
  const folders = S.folders || [], loose = looseBookmarks();
  $('bmbar').replaceChildren(
    ...folders.map(folderButton),
    ...(folders.length && loose.length ? [el('span', { class: 'bmsep' })] : []),
    ...loose.map(bookmarkButton),
    ...(folders.length || loose.length ? [] : [el('span', { class: 'empty', textContent: 'Sin marcadores: usa ☆ para guardar la página actual' })]),
    el('button', { class: 'addfold', title: 'Nueva carpeta de marcadores', textContent: '＋ Carpeta', on: { click: (e) => send({ t: 'folder-ask', x: leftOf(e) }) } }));
}
