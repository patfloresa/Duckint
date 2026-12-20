const unlockHint = (s) => {
  if (s.create) return 'Tus contraseñas quedan cifradas en este PC (Argon2id + AES-256-GCM + DPAPI). Si olvidas la maestra no se pueden recuperar.';
  const site = s.after === 'fill' && s.origin && s.origin !== 'null';
  return site ? 'Desbloquéala para rellenar tu cuenta de ' + hostOf(s.origin) + '.' : 'Desbloquéala para continuar.';
};

views.unlock = (s) => {
  const go = () => {
    if (!same(a, b)) return;
    const data = { pw: a.value, after: s.after || '' };
    send(s.create ? { t: 'vault-create', ...data } : { t: 'vault-unlock', ...data });
    a.value = ''; if (b) b.value = '';
  };
  const a = password(s.create ? 'Contraseña maestra (8 a 16 caracteres)' : 'Contraseña maestra', go);
  const b = s.create ? password('Repítela', go) : null;
  return card(
    head(s.create ? '🔑 Crear bóveda de contraseñas' : '🔑 Bóveda bloqueada'),
    el('p', { textContent: unlockHint(s) }),
    a, b, errBox(),
    actions(btn('Ahora no', close), btn(s.create ? 'Crear' : 'Desbloquear', go, 'primary')));
};
