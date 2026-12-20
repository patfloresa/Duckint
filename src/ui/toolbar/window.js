// ---------- ventana: arrastrar desde la zona de pestañas, botones propios ----------
const isDragArea = (t) => t.id === 'tabs' || t.id === 'top' || t.id === 'priv' || t.classList.contains('drag');
$('top').addEventListener('mousedown', (e) => {
  if (e.button === 0 && isDragArea(e.target)) send(e.detail === 2 ? { t: 'win-max' } : { t: 'win-drag' });
});
for (const [id, dir] of [['grip-n', 'North'], ['grip-nw', 'NorthWest'], ['grip-ne', 'NorthEast']]) {
  $(id).addEventListener('mousedown', (e) => {
    if (e.button === 0 && !S.maximized) { e.preventDefault(); send({ t: 'win-resize', dir }); }
  });
}

function renderWindow() {
  $('wmax').innerHTML = S.maximized ? '&#xE923;' : '&#xE922;';
  $('wmax').title = S.maximized ? 'Restaurar' : 'Maximizar';
  $('priv').hidden = !S.private;
}
