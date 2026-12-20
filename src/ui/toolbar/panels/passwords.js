let vaultItems = [];

panels.passwords = {
  build() {
    send({ t: 'vault-list' });
    let here = ''; try { here = S.url ? new URL(S.url).origin : ''; } catch (_) {}
    const origin = input('Sitio (ej. https://portal.ejemplo.cl)', { value: here });
    const user = input('Usuario');
    const pass = input('Contraseña', { type: 'password', autocomplete: 'off' });
    const add = () => { send({ t: 'vault-add', origin: origin.value.trim(), user: user.value, pass: pass.value }); pass.value = ''; };
    return [
      phead('Contraseñas guardadas'), listBox('pwlist', emptyItem('Cargando…')),
      h3('Agregar manualmente'), origin, user, pass, errBox(),
      el('div', { class: 'actions' }, btn('Agregar', add, 'primary')),
      h3('Nunca ofrecer guardar en'), listBox('nslist'),
    ];
  },
  refresh() {
    fillList('nslist', S.neverSave || [], (origin) => el('li', {},
      el('div', { class: 'info' }, el('div', { textContent: origin })),
      button('del', 'Quitar', () => send({ t: 'nosave-remove', origin }))),
    'Ningún sitio. Se agregan con «Nunca para este sitio» al guardar.');
  },
};

function showVault(items) {
  vaultItems = items;
  fillList('pwlist', items, ({ origin, user }) => el('li', {},
    el('div', { class: 'info' }, el('div', { textContent: user || '(sin usuario)' }), sub(origin), el('span', { class: 'sub' })),
    el('button', { textContent: 'Ver', on: { click: () => send({ t: 'vault-reveal', origin, user }) } }),
    button('del', 'Borrar', () => { if (confirm('¿Borrar la contraseña de ' + user + ' en ' + origin + '?')) send({ t: 'vault-delete', origin, user }); })),
  'La bóveda está vacía.');
}

// La contraseña se muestra 15 segundos en su fila.
function revealPassword(origin, user, pass) {
  const i = vaultItems.findIndex((it) => it.origin === origin && it.user === user);
  const span = $('pwlist')?.children[i]?.querySelector('.info > span');
  if (!span) return;
  span.replaceChildren(el('code', { class: 'pw', textContent: pass }));
  setTimeout(() => span.replaceChildren(), 15000);
}
