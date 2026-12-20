let importFrom = null; // navegador elegido en el panel (se mantiene al volver a abrirlo)

// Lo que se puede traer: [tipo, título, explicación].
const importKinds = (browser) => [
  ['bookmarks', 'Marcadores', 'Barra de marcadores y otras carpetas'],
  ['tabs', 'Pestañas abiertas', 'Se abren suspendidas. Con ' + browser + ' abierto se toman las de su sesión anterior'],
  ['history', 'Historial', 'Hasta las 5000 páginas visitadas más recientes'],
  ['passwords', 'Contraseñas', 'Las que ' + browser + ' permite leer desde fuera'],
  ['passwords-csv', 'Contraseñas desde CSV', 'Toma el CSV exportado más reciente de Descargas y lo borra al terminar'],
];

function importStatus(kind, cls, text) {
  const s = $('imp-' + kind);
  if (s) { s.className = cls; s.textContent = text; }
}
const showImportResult = (r) => importStatus(r.kind, r.ok ? 'sub' : 'err', (r.ok ? '✓ ' : '') + r.msg);

panels.import = {
  build() {
    const browsers = S.browsers || [], title = phead('Importar desde otro navegador');
    if (!browsers.length) return [title, el('p', { textContent: 'No se encontró Brave, Edge, Chrome, Vivaldi ni Opera en este usuario de Windows.' })];
    const locked = S.vault !== 'unlocked';
    const pw = input(S.vault === 'none' ? 'Crea la contraseña maestra de la bóveda (8 a 16 caracteres)' : 'Contraseña maestra de la bóveda',
      { type: 'password', autocomplete: 'off' });
    const go = (what) => {
      for (const k of what === 'all' ? ['bookmarks', 'tabs', 'history', 'passwords'] : [what]) importStatus(k, 'sub', 'Importando…');
      send({ t: 'import', what, from: importFrom, pw: pw.value });
    };
    const kindRow = ([kind, name, hint]) => el('li', {},
      el('div', { class: 'info' }, el('div', { textContent: name }), sub(hint), el('div', { class: 'sub', id: 'imp-' + kind })),
      btn('Importar', () => go(kind)));

    const top = el('div'), help = el('div');
    const select = (id) => {
      const b = browsers.find((x) => x.id === id) || browsers[0];
      importFrom = b.id;
      top.replaceChildren(
        el('p', { textContent: 'Lee el último perfil usado de ' + b.name + '. No borra ni cambia nada ahí y no duplica lo que ya tienes.' }),
        el('ul', { class: 'list' }, ...importKinds(b.name).map(kindRow)));
      help.replaceChildren(
        h3('Si ' + b.name + ' no deja leer las contraseñas'),
        el('p', { textContent: '1. En ' + b.name + ' abre ' + b.page + ' y usa «Exportar contraseñas». Guarda el archivo en Descargas.' }),
        el('p', { textContent: '2. Vuelve aquí y pulsa Importar en «Contraseñas desde CSV». El CSV se sobrescribe y se borra al terminar.' }),
        errBox(),
        el('div', { class: 'actions' },
          btn('Copiar ' + b.page, () => navigator.clipboard && navigator.clipboard.writeText(b.page)),
          btn('Importar todo', () => go('all'), 'primary')));
    };
    select(importFrom);
    return [title, choice(browsers.map((b) => [b.id, b.name]), () => importFrom, select), top,
      locked ? h3('Bóveda') : null, locked ? pw : null, help];
  },
};
