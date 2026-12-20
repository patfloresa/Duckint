views.info = (s) => {
  timer = setTimeout(close, s.text.length > 60 ? 8000 : 2500);
  const style = 'white-space:normal' + (s.error ? ';color:var(--danger)' : '');
  return card(el('div', { class: 'head' },
    el('h1', { class: s.error ? '' : 'ok', textContent: (s.error ? '' : '✓ ') + s.text, style }), button('x', '×', close)));
};
