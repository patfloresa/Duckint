const SUG_ICONS = { s: '🔍', b: '★', h: '🕘' };

views.suggest = (s) => el('div', { class: 'sug' }, ...(s.items || []).map((it, i) => el('div', {
  class: 'it' + (i === (s.sel || 0) ? ' sel' : ''),
  on: { mousedown: (e) => { e.preventDefault(); send({ t: 'navigate', url: it.url }); } },
},
el('span', { class: 'ic', textContent: SUG_ICONS[it.kind] || '•' }),
el('span', { class: 'tt', textContent: it.title || it.url }),
it.kind === 's' ? null : el('span', { class: 'uu', textContent: '— ' + it.url }))));
