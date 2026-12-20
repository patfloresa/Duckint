// Clic medio o Ctrl+clic en un enlace: se abre en una pestaña nueva de fondo (sin cambiar de pestaña).
const linkOf = (e) => {
  const a = e.target && e.target.closest && e.target.closest('a[href]');
  return a && /^https?:/i.test(a.href) ? a.href : null;
};
const openBg = (e) => {
  const url = linkOf(e);
  if (!url) return;
  e.preventDefault();
  e.stopPropagation();
  post({ t: 'open-bg', url });
};
document.addEventListener('auxclick', (e) => { if (e.button === 1) openBg(e); }, true);
document.addEventListener('click', (e) => { if (e.button === 0 && (e.ctrlKey || e.metaKey) && !e.shiftKey) openBg(e); }, true);
