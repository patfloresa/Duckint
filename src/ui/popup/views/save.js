views.save = (s) => {
  const go = () => {
    if (!same(a, b)) return;
    send({ t: 'save-login', accept: true, pw: a ? a.value : '' });
    if (a) a.value = ''; if (b) b.value = '';
  };
  const a = s.vault === 'unlocked' ? null : password(s.vault === 'none' ? 'Crea una contraseña maestra (8 a 16 caracteres)' : 'Contraseña maestra', go);
  const b = s.vault === 'none' ? password('Repítela', go) : null;
  const bold = (text) => el('b', { textContent: text });
  return card(
    head('🔑 Guardar contraseña'),
    el('p', {}, '¿Guardar la contraseña de ', bold(s.user || '(sin usuario)'), ' para ', bold(hostOf(s.origin)), '?'),
    a, b, errBox(),
    actions(
      link('Nunca para este sitio', () => send({ t: 'save-login', accept: false, never: true })),
      btn('Ahora no', () => send({ t: 'save-login', accept: false })), btn('Guardar', go, 'primary')));
};
