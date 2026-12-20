// Marcador en edición: el borrador sobrevive a los render() que llegan mientras se escribe.
let bmEdit = null;

panels.bookmarks = {
  build: () => [phead('Marcadores'), listBox('bmlist')],
  // Agrupados: una sección por carpeta (aunque esté vacía) y al final los sueltos de la barra.
  refresh() {
    if (bmEdit && !S.bookmarks.some((b) => b.url === bmEdit.url)) bmEdit = null;
    const folders = S.folders || [], loose = looseBookmarks();
    const group = (text) => el('li', { class: 'bmgroup' }, el('span', { textContent: text }));
    const rows = folders.flatMap((f) => {
      const inside = S.bookmarks.filter((b) => b.folder === f);
      return [group('📁 ' + f + ' (' + inside.length + ')'),
        ...(inside.length ? inside.map(bookmarkRow) : [emptyItem('Carpeta vacía: mueve marcadores aquí desde «Editar» en la barra (clic derecho).')])];
    });
    if (folders.length && loose.length) rows.push(group('Barra de marcadores'));
    rows.push(...loose.map(bookmarkRow));
    fillList('bmlist', rows, (r) => r, 'Todavía no hay marcadores.');
  },
};

const editBookmark = (draft) => { bmEdit = draft; refreshPanel(); };

const bookmarkRow = (b) => bmEdit && bmEdit.url === b.url ? bookmarkEditor(b, bmEdit) : el('li',
  { class: 'click', on: { click: () => { send({ t: 'open-url', url: b.url }); closePanel(); } } },
  favicon(b.icon, b.url),
  el('div', { class: 'info' }, el('div', { textContent: b.title || b.url }), sub(b.url)),
  el('button', { textContent: 'Editar', on: { click: inner(() => editBookmark({ url: b.url, title: b.title || '', newUrl: b.url })) } }),
  button('del', 'Quitar', inner(() => send({ t: 'bm-remove', url: b.url }))));

function bookmarkEditor(b, draft) {
  const msg = el('div', { class: 'err', textContent: draft.err || '' });
  const setErr = (text) => { draft.err = text; msg.textContent = text; };
  const save = () => {
    const newUrl = draft.newUrl.trim(), bad = urlError(newUrl);
    if (bad) return setErr(bad);
    send({ t: 'bm-edit', url: b.url, title: draft.title, newUrl });
    bmEdit = null;
  };
  const cancel = () => editBookmark(null);
  const field = (name, placeholder, changed) => el('input', { type: 'text', value: draft[name], placeholder, on: {
    input: (e) => { draft[name] = e.target.value; changed?.(); },
    focus: () => { draft.field = name; },
    keydown: (e) => { if (e.key === 'Enter') save(); else if (e.key === 'Escape') { e.stopPropagation(); cancel(); } },
  } });
  const fields = { title: field('title', 'Nombre'), newUrl: field('newUrl', 'https://…', () => setErr('')) };
  // Primera vez: nombre seleccionado. Si un render() rehízo la fila, el cursor vuelve al campo donde estaba.
  const first = !draft.field;
  setTimeout(() => {
    const f = fields[draft.field || 'title'];
    if (!f.isConnected) return;
    f.focus();
    if (first) f.select(); else f.setSelectionRange(f.value.length, f.value.length);
  });
  return el('li', { class: 'bmedit' },
    favicon(b.icon, b.url),
    el('div', { class: 'info' }, fields.title, fields.newUrl, msg),
    el('button', { textContent: 'Guardar', on: { click: save } }),
    el('button', { textContent: 'Cancelar', on: { click: cancel } }));
}
