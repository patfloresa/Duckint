let flashSaved = () => {};

panels.settings = {
  build() {
    const s = { ...S.settings };
    const save = () => send({ t: 'settings-set', settings: s });
    const saved = el('span', { class: 'saved', textContent: 'Guardado' });
    flashSaved = () => { saved.classList.add('show'); setTimeout(() => saved.classList.remove('show'), 1200); };

    // Controles: cada uno lee y guarda un campo de la configuración.
    const pick = (key, options, changed) => choice(options, () => s[key], (v) => { s[key] = v; if (changed?.(v) !== false) save(); });
    const minutes = (key, options) => el('select', { on: { change: (e) => { s[key] = Number(e.target.value); save(); } } },
      ...options.map(([value, text]) => el('option', { value, textContent: text, selected: value === s[key] })));
    const check = (key, changed) => el('input', { type: 'checkbox', checked: s[key] !== false,
      on: { change: (e) => { s[key] = e.target.checked; save(); changed?.(); } } });

    const custom = input('https://buscador.ejemplo/?q=%s', { value: s.custom_search || '',
      on: { change: () => { s.custom_search = custom.value.trim(); save(); } } });
    const showCustom = () => { custom.style.display = s.search === 'custom' ? '' : 'none'; };
    showCustom();
    // «Personalizado» sin plantilla todavía no se guarda: falta escribirla.
    const searchChanged = (v) => { showCustom(); return v !== 'custom' || !!s.custom_search; };
    const gpuNote = el('div', { class: 'sub', id: 'gpumsg', style: 'margin-top:6px' });

    return [
      phead('Configuración', saved),
      h3('Buscador'),
      pick('search', [...S.engines.map((e) => [e.id, e.name]), ['custom', 'Personalizado']], searchChanged),
      custom,
      h3('Tema'),
      pick('theme', [['system', 'Como Windows'], ['light', 'Claro'], ['dark', 'Oscuro']]),
      note('Se aplica a la barra y a las páginas que respetan el tema claro/oscuro.'),
      h3('Color de acento'),
      pick('accent', Object.entries(ACCENTS).map(([id, a]) => [id, '● ' + a[2]])),
      h3('Memoria y seguridad'),
      row('Suspender pestañas sin usar después de', minutes('suspend_minutes', [[0, 'Nunca'], [5, '5 min'], [10, '10 min'], [30, '30 min'], [60, '1 hora']])),
      row('Bloquear la bóveda tras', minutes('autolock_minutes', [[5, '5 min'], [15, '15 min'], [30, '30 min'], [60, '1 hora']])),
      ...clearDataSection(),
      h3('Anuncios y rastreo'),
      row('Bloquear anuncios y rastreadores (EasyList + EasyPrivacy, se actualizan solas cada 4 días)', check('adblock')),
      row('Anti-rastreo: prevención de rastreo estricta, señal Global Privacy Control (no vender ni compartir mis datos) y quitar utm_, fbclid, gclid… de los enlaces', check('antitrack')),
      h3('Rendimiento'),
      row('Usar aceleración por hardware (GPU). Sin ella, el video y las animaciones los dibuja la CPU: más lento, útil solo para diagnosticar cuelgues o fallos gráficos.',
        check('gpu', () => { gpuNote.textContent = 'Se aplica al cerrar y volver a abrir Duckint.'; })),
      gpuNote,
      h3('Navegador predeterminado'),
      note('Windows no deja que un programa se ponga solo como predeterminado: Duckint se registra y abre la configuración de Windows para que lo elijas.'),
      el('div', { class: 'actions', style: 'justify-content:flex-start;margin-top:0' }, btn('Registrar Duckint como navegador', () => send({ t: 'default-browser' }))),
      el('div', { class: 'sub', id: 'defmsg', style: 'margin-top:6px' }),
      errBox(),
    ];
  },
};

function showDefaultResult(r) {
  const m = $('defmsg'); if (!m) return;
  m.className = r.ok ? 'sub' : 'err';
  m.textContent = r.ok ? '✓ Registrado. En la ventana de Windows que se abrió, elige Duckint para HTTP y HTTPS.' : r.error;
}
