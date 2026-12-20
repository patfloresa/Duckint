// ---------- botones fijos: qué manda cada uno ----------
const CLICKS = {
  wmin: { t: 'win-min' },
  wmax: { t: 'win-max' },
  wclose: { t: 'win-close' },
  back: { t: 'back' },
  fwd: { t: 'forward' },
  reload: { t: 'reload' },
  zout: { t: 'zoom-step', d: -1 },
  zpct: { t: 'zoom-reset' },
  zin: { t: 'zoom-step', d: 1 },
  key: { t: 'key-click' },
  dl: { t: 'open-panel', name: 'downloads' },
  star: { t: 'bm-toggle' },
  more: { t: 'menu-toggle' },
};
for (const [id, msg] of Object.entries(CLICKS)) $(id).addEventListener('click', () => send(msg));

// Un clic en la barra cierra la burbuja, salvo en los botones que la abren: ahí el segundo clic la cierra.
document.addEventListener('mousedown', () => send({ t: 'toolbar-click' }));
for (const id of ['more', 'dl']) $(id).addEventListener('mousedown', (e) => e.stopPropagation());

const keyHint = () => {
  if (S.vault === 'none') return 'Crear bóveda de contraseñas';
  if (S.vault === 'locked') return 'Bóveda bloqueada: clic para desbloquear';
  return S.creds.length ? 'Rellenar contraseña (' + S.creds.join(', ') + ')' : 'Contraseñas';
};

function renderButtons() {
  const zoom = Math.round((S.zoom || 1) * 100);
  $('zoom').classList.toggle('changed', zoom !== 100);
  $('zpct').textContent = zoom + ' %';

  $('star').classList.toggle('on', !!S.bookmarked);
  $('star').innerHTML = S.bookmarked ? '&#9733;' : '&#9734;';
  $('star').disabled = !S.url;

  $('key').classList.toggle('has', S.creds.length > 0);
  $('key').title = keyHint();

  const downloading = S.downloads.filter((d) => d.state === 'progress').length;
  $('dl').classList.toggle('busy', downloading > 0);
  $('dlcount').textContent = downloading;
}
