// Bóveda bloqueada al hacer clic en un campo: aviso chico, sin input, para no quitar el foco.
views.locked = () => card(
  head('🔒 Bóveda bloqueada'),
  actions(btn('Ahora no', close), btn('Desbloquear', () => send({ t: 'vault-ask' }), 'primary')));
