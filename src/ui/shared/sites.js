const hostOf = (url) => { try { return new URL(url).host; } catch (_) { return url || ''; } };

// Ícono del sitio (favicon guardado) o su inicial si todavía no hay.
const favicon = (icon, url) => icon
  ? el('img', { class: 'fav', src: icon, alt: '' })
  : el('span', { class: 'fav l', textContent: (hostOf(url).replace(/^www\./, '')[0] || '•').toUpperCase() });

// Error de una URL escrita a mano (se acepta sin https://), o '' si vale. Rust la vuelve a revisar.
const urlError = (url) => /^https?:\/\/\S+$/i.test(url.includes('://') ? url : 'https://' + url)
  ? '' : 'La URL tiene que empezar con http:// o https://';
