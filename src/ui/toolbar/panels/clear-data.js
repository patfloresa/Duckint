// «Privacidad», dentro de la configuración. Cada opción: [dato, texto, marcada al abrir].
const CLEAR_OPTIONS = [
  ['history', 'Historial', true],
  ['cache', 'Caché e imágenes (incluye service workers; arregla "Problema al cargar" de Drive/Docs)', true],
  ['cookies', 'Cookies (cierra las sesiones iniciadas)', false],
  ['site', 'Datos de sitios (almacenamiento local, IndexedDB)', false],
];

function clearDataSection() {
  const boxes = CLEAR_OPTIONS.map(([key, label, checked]) => ({ key, label, box: el('input', { type: 'checkbox', checked }) }));
  const msg = el('span', { class: 'sub', id: 'clear-msg' });
  const go = () => {
    const pick = Object.fromEntries(boxes.map(({ key, box }) => [key, box.checked]));
    if (!Object.values(pick).some(Boolean)) return;
    if (pick.cookies && !confirm('Borrar las cookies cierra la sesión en todos los sitios. ¿Continuar?')) return;
    msg.textContent = 'Borrando…';
    send({ t: 'clear-data', ...pick });
  };
  return [
    h3('Privacidad'),
    ...boxes.map(({ label, box }) => el('div', { class: 'row' }, el('label', {}, box, ' ' + label))),
    el('div', { class: 'row' }, btn('Borrar datos de navegación', go), msg),
    note('Las contraseñas de la bóveda no se borran. Recarga la página después de borrar.'),
  ];
}

function showClearResult(r) { const m = $('clear-msg'); if (m) m.textContent = r.ok ? '✓ Datos borrados' : ''; }
