// Navegación interna (pushState/replaceState/atrás): avisa la URL nueva para que la pestaña
// no vuelva a la portada al reactivarse tras suspenderse. El navegador toma la URL del mensaje.
let lastHref = location.href;
const urlChanged = () => setTimeout(() => {
  if (location.href === lastHref) return;
  lastHref = location.href;
  post({ t: 'url-changed', title: document.title });
  if (typeof schedule === 'function') schedule(); // paso siguiente de un login sin recargar
}, 0);
for (const m of ['pushState', 'replaceState']) {
  const orig = history[m];
  history[m] = function (...args) { const r = orig.apply(this, args); urlChanged(); return r; };
}
window.addEventListener('popstate', urlChanged);
window.addEventListener('hashchange', urlChanged);
