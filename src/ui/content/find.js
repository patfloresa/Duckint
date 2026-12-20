// Buscar en la página (Ctrl+F): resalta todas las coincidencias con la CSS Custom Highlight API
// (no toca el DOM de la página) y lleva la actual a la vista.
let findQ = '', findRanges = [], findIdx = -1, findCss = false;
const findStyle = () => {
  if (findCss) return;
  findCss = true;
  const css = '::highlight(navfind){background:#fde047;color:#111}::highlight(navfind-cur){background:#f97316;color:#111}';
  try {
    const sheet = new CSSStyleSheet(); // hoja construida: no la bloquea el CSP de la página
    sheet.replaceSync(css);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  } catch (_) {
    const s = document.createElement('style');
    s.textContent = css;
    (document.head || document.documentElement).append(s);
  }
};
window.__navFind = (q, dir) => {
  const H = window.CSS && CSS.highlights;
  try {
    if (!q) {
      findQ = ''; findRanges = []; findIdx = -1;
      if (H) { H.delete('navfind'); H.delete('navfind-cur'); }
      return;
    }
    if (q !== findQ || findRanges.some((r) => !r.startContainer.isConnected)) {
      findQ = q; findRanges = []; findIdx = -1;
      const needle = q.toLowerCase();
      const root = document.body || document.documentElement;
      const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
        acceptNode: (n) => /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE)$/.test((n.parentElement || {}).tagName || 'SCRIPT')
          ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
      });
      for (let n; (n = walker.nextNode()) && findRanges.length < 1000;) {
        const text = n.data.toLowerCase();
        if (text.length !== n.data.length) continue; // minúsculas que cambian el largo: offsets no confiables
        let k = text.indexOf(needle);
        if (k < 0 || !visible(n.parentElement)) continue;
        while (k >= 0 && findRanges.length < 1000) {
          const r = new Range();
          r.setStart(n, k);
          r.setEnd(n, k + needle.length);
          findRanges.push(r);
          k = text.indexOf(needle, k + needle.length);
        }
      }
      // La primera coincidencia desde donde está el scroll, como Chrome.
      const i = findRanges.findIndex((r) => r.getBoundingClientRect().bottom >= 0);
      findIdx = findRanges.length ? Math.max(i, 0) : -1;
    } else if (findRanges.length) {
      findIdx = (findIdx + dir + findRanges.length) % findRanges.length;
    }
    if (H && window.Highlight) {
      findStyle();
      H.set('navfind', new Highlight(...findRanges));
      if (findIdx >= 0) {
        const cur = new Highlight(findRanges[findIdx]);
        cur.priority = 1;
        H.set('navfind-cur', cur);
      } else H.delete('navfind-cur');
    }
    const r = findRanges[findIdx];
    if (r) {
      const box = r.getBoundingClientRect();
      if (box.top < 0 || box.bottom > innerHeight || box.left < 0 || box.right > innerWidth) {
        r.startContainer.parentElement.scrollIntoView({ block: 'center', inline: 'nearest' });
      }
    }
  } finally {
    post({ t: 'find-result', i: findIdx + 1, n: findRanges.length });
  }
};
