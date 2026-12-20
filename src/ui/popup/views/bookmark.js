views.bmedit = (s) => {
  const folders = s.folders || [];
  const go = () => {
    const newUrl = url.value.trim(), bad = urlError(newUrl);
    if (bad) return showErr(bad);
    send({ t: 'bm-edit', url: s.url, title: name.value, newUrl, folder: folder.value });
  };
  const name = textField(s.title || '', 'Nombre', go);
  const url = textField(s.url, 'https://…', go);
  // Carpeta: «Barra de marcadores» = suelto. Solo se muestra si ya hay carpetas.
  const folder = el('select', {}, el('option', { value: '', textContent: '★ Barra de marcadores' }),
    ...folders.map((f) => el('option', { value: f, textContent: '📁 ' + f })));
  folder.value = s.folder || '';
  setTimeout(() => name.select(), 40);
  return card(
    head('Editar marcador'), name, url,
    folders.length ? el('label', { class: 'fl' }, el('span', { textContent: 'Carpeta' }), folder) : null,
    errBox(),
    actions(btn('Cancelar', close), btn('Guardar', go, 'primary')));
};
