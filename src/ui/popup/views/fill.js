const account = (user) => el('div', { class: 'acc' },
  el('span', { class: 'avatar', textContent: (user || '?').slice(0, 1).toUpperCase() }),
  el('span', { class: 'who', textContent: user || '(sin usuario)' }),
  btn('Rellenar', () => send({ t: 'fill', user }), 'primary'));

views.fill = (s) => card(
  head('🔑 Iniciar sesión en ' + hostOf(s.origin)),
  ...(s.creds.length ? s.creds.map(account)
    : [el('p', { textContent: 'No hay contraseñas guardadas para este sitio. Se ofrecerá guardarla cuando inicies sesión.' })]),
  actions(link('Administrar contraseñas', () => send({ t: 'open-panel', name: 'passwords' }))));
