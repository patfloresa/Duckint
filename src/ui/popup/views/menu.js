// `stay`: la acción abre otra burbuja o un panel, que ya reemplaza a este menú.
const menuItem = ({ text, hint, msg, stay }) => el('button', { class: 'mi', on: { click: () => { send(msg); if (!stay) close(); } } },
  el('span', { textContent: text }), hint ? el('span', { class: 'hint', textContent: hint }) : null);
const panelItem = (text, name, hint) => ({ text, hint, stay: true, msg: { t: 'open-panel', name } });

// Grupos del menú, separados por una línea.
const menuGroups = (s) => [
  [
    { text: 'Nueva ventana privada', hint: 'Ctrl+Mayús+N', msg: { t: 'private' } },
    { text: 'Buscar en la página', hint: 'Ctrl+F', msg: { t: 'find-open' }, stay: true },
  ],
  [
    panelItem('Contraseñas', 'passwords'),
    panelItem('Historial', 'history', 'Ctrl+H'),
    panelItem('Descargas', 'downloads', 'Ctrl+J'),
    panelItem('Marcadores', 'bookmarks'),
  ],
  [
    panelItem('Importar desde otro navegador', 'import'),
    panelItem('Configuración', 'settings'),
    ...(s.vault === 'unlocked' ? [{ text: 'Bloquear bóveda', msg: { t: 'vault-lock' } }] : []),
  ],
];

views.menu = (s) => el('div', { class: 'menu' },
  ...menuGroups(s).flatMap((group, i) => [...(i ? [el('hr')] : []), ...group.map(menuItem)]));
