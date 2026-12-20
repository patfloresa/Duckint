// ---------- API llamada desde Rust (App::popup_call) ----------
const focusInput = () => root.querySelector('input')?.focus();

window.pop = {
  show(s) {
    clearTimeout(timer);
    mode = s.mode;
    root.replaceChildren((views[mode] || (() => card()))(s));
    report();
    if (root.querySelector('input')) setTimeout(focusInput, 30);
  },
  // Progreso de descargas con la burbuja abierta: rehace la lista sin perder el scroll.
  update(s) {
    if (mode !== 'downloads' || s.mode !== mode) return;
    const top = root.querySelector('.dllist')?.scrollTop || 0;
    root.replaceChildren(views.downloads(s));
    const list = root.querySelector('.dllist'); if (list) list.scrollTop = top;
  },
  focusInput,
  select(i) { root.querySelectorAll('.sug .it').forEach((n, k) => n.classList.toggle('sel', k === i)); },
  result(r) { if (!r.ok) showErr(r.error); },
  findCount: showFindCount,
  accent: applyAccent,
};
document.addEventListener('keydown', (e) => { if (e.key === 'Escape' && mode !== 'suggest') close(); });
