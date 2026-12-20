// Carpeta abierta desde la barra: sus marcadores, con editar y acciones de la carpeta.
const folderItem = ({ url, title, icon }) => {
  const edit = () => send({ t: 'bm-edit-open', url });
  return el('div', { class: 'fit', title: url, on: {
    click: () => { send({ t: 'open-url', url }); close(); },
    auxclick: (e) => { if (e.button === 1) send({ t: 'open-url', url, newTab: true }); },
    contextmenu: (e) => { e.preventDefault(); edit(); },
  } },
  favicon(icon, url),
  el('span', { class: 'ft', textContent: title || url }),
  button('x ed', '✎', (e) => { e.stopPropagation(); edit(); }, { title: 'Editar o mover' }));
};

// Eliminar en dos pasos; los marcadores no se borran, vuelven a la barra.
const deleteFolder = (name, empty) => {
  let sure = false;
  const del = button('link danger', 'Eliminar carpeta', () => {
    if (sure) return send({ t: 'folder-delete', name });
    sure = true;
    del.textContent = empty ? '¿Seguro? Clic otra vez' : '¿Seguro? Sus marcadores vuelven a la barra';
  });
  return del;
};

views.folder = ({ name, items = [] }) => el('div', {},
  el('div', { class: 'dlhead' }, el('h1', { textContent: '📁 ' + name }), closeX()),
  items.length ? el('div', { class: 'dllist' }, ...items.map(folderItem))
    : el('div', { class: 'dlempty', textContent: 'Carpeta vacía. Para mover un marcador aquí: clic derecho sobre él → Carpeta.' }),
  el('div', { class: 'ffoot' }, link('Renombrar', () => send({ t: 'folder-ask', old: name })), deleteFolder(name, !items.length)));
