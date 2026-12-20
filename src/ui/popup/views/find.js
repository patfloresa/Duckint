views.find = (s) => {
  const find = (dir) => send({ t: 'find', q: q.value, dir });
  const q = el('input', { class: 'fq', placeholder: 'Buscar en la página', value: s.q || '', spellcheck: false, on: {
    input: () => find(0),
    keydown: onEnter((e) => { e.preventDefault(); find(e.shiftKey ? -1 : 1); }),
  } });
  const arrow = (text, dir, title) => button('x', text, () => { find(dir); q.focus(); }, { title });
  if (s.q) setTimeout(() => { q.select(); find(0); }, 0);
  return el('div', { class: 'find' }, q, el('span', { class: 'count', id: 'fcount' }),
    arrow('↑', -1, 'Anterior (Mayús+Enter)'), arrow('↓', 1, 'Siguiente (Enter)'), closeX());
};

function showFindCount(i, n) {
  const count = $('fcount'); if (!count) return;
  const searching = !!root.querySelector('.fq').value;
  count.textContent = !searching ? '' : n ? i + ' de ' + n + (n >= 1000 ? '+' : '') : 'Sin resultados';
  count.classList.toggle('none', searching && !n);
}
