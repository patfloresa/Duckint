views.download = (s) => {
  timer = setTimeout(close, 5000);
  return card(
    head('⤓ Descarga iniciada'),
    el('p', {}, el('b', { textContent: s.name })),
    el('div', { class: 'bar' }, el('i')),
    actions(link('Ver descargas (Ctrl+J)', () => send({ t: 'open-panel', name: 'downloads' }))));
};
