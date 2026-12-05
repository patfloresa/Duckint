// Script inyectado en cada página (solo actúa en el frame principal).
// Detecta formularios de login, avisa al navegador cuando se envía una contraseña
// y expone __navFill para que el navegador rellene usuario/contraseña desde la bóveda.
// Nada se guarda en cookies, localStorage ni sessionStorage.
(() => {
  if (window.top !== window || window.__navInit) return;
  window.__navInit = true;

  const post = (m) => { try { window.chrome.webview.postMessage(JSON.stringify(m)); } catch (_) {} };
  const visible = (el) => !!(el && (el.offsetWidth || el.offsetHeight || el.getClientRects().length));
  const isUserInput = (i) => /^(text|email|tel|)$/.test((i.getAttribute('type') || '').toLowerCase());
  const pwFields = () => [...document.querySelectorAll('input[type=password]')].filter(visible);

  const userFieldFor = (pw) => {
    const scope = pw.form || document;
    const inputs = [...scope.querySelectorAll('input')].filter((i) => visible(i) && isUserInput(i));
    let before = null;
    for (const i of inputs) {
      if (i.compareDocumentPosition(pw) & Node.DOCUMENT_POSITION_FOLLOWING) before = i;
    }
    return before || inputs.find((i) => /user|mail|login|rut|account/i.test(i.name + i.id + i.autocomplete)) || null;
  };

  // Logins en dos pasos (usuario en una vista, contraseña en otra): se recuerda solo en memoria.
  let lastUser = '';
  document.addEventListener('input', (e) => {
    const t = e.target;
    if (t && t.tagName === 'INPUT' && isUserInput(t) && t.value) lastUser = t.value;
  }, true);

  let lastSent = '';
  const capture = () => {
    const pw = pwFields().find((p) => p.value);
    if (!pw) return;
    const uf = userFieldFor(pw);
    const u = (uf && uf.value) || lastUser;
    const sig = u + '\u0000' + pw.value;
    if (sig === lastSent) return;
    lastSent = sig;
    post({ t: 'login-submit', u, p: pw.value });
  };
  document.addEventListener('submit', capture, true);
  document.addEventListener('click', (e) => {
    const b = e.target && e.target.closest && e.target.closest('button, input[type=submit], [role=button]');
    if (b) capture();
  }, true);
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && e.target && e.target.type === 'password') capture();
    const k = (e.key || '').toLowerCase();
    if (e.ctrlKey && !e.altKey && !e.shiftKey && ['t', 'w', 'l', 'h', 'j', 'f'].includes(k)) {
      e.preventDefault();
      post({ t: 'key', k });
    } else if (e.ctrlKey && e.shiftKey && !e.altKey && k === 'n') {
      e.preventDefault();
      post({ t: 'key', k: 'n' }); // ventana privada
    } else if (e.ctrlKey && e.shiftKey && !e.altKey && k === 't') {
      e.preventDefault();
      post({ t: 'key', k: 'reopen' }); // reabrir la última pestaña cerrada
    }
  }, true);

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

  // Al pasar a segundo plano: guarda scroll y minuto del video (para restaurarlos si se suspende).
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState !== 'hidden') return;
    const v = [...document.querySelectorAll('video')].find((x) => x.currentTime > 0);
    post({ t: 'state', y: Math.round(window.scrollY), media: v ? Math.floor(v.currentTime) : 0 });
  });
  window.__navRestore = (y, t) => {
    const scroll = () => { if (y > 0 && window.scrollY < 50) window.scrollTo(0, y); };
    scroll(); setTimeout(scroll, 800); setTimeout(scroll, 2500); // páginas que cargan contenido tarde
    if (t > 5) {
      let tries = 0;
      const iv = setInterval(() => {
        const v = document.querySelector('video');
        if (v && v.readyState >= 1) { v.currentTime = t; clearInterval(iv); }
        else if (++tries > 50) clearInterval(iv);
      }, 300);
    }
  };

  // Llamadas (Meet, Teams, Zoom web…): con cámara/micrófono/pantalla compartida o una conexión
  // WebRTC viva, avisa al navegador para que no suspenda la pestaña aunque esté de fondo y en
  // silencio (IsDocumentPlayingAudio no basta: con nadie hablando da falso y se cortaba la llamada).
  (() => {
    const tracks = new Set();
    const peers = new Set();
    let last = false;
    const report = () => {
      for (const t of tracks) if (t.readyState === 'ended') tracks.delete(t);
      for (const pc of peers) if (pc.connectionState === 'closed' || pc.signalingState === 'closed') peers.delete(pc);
      const on = tracks.size > 0 || peers.size > 0;
      if (on !== last) { last = on; post({ t: 'in-call', on }); }
    };
    const watchStream = (s) => {
      if (!s || !s.getTracks) return s;
      for (const t of s.getTracks()) {
        tracks.add(t);
        t.addEventListener('ended', report);
        const stop = t.stop;
        t.stop = function () { const r = stop.apply(this, arguments); tracks.delete(this); report(); return r; };
      }
      report();
      return s;
    };
    const md = navigator.mediaDevices;
    if (md) {
      for (const m of ['getUserMedia', 'getDisplayMedia']) {
        const orig = md[m];
        if (typeof orig === 'function') md[m] = function () { return orig.apply(this, arguments).then(watchStream); };
      }
    }
    const PC = window.RTCPeerConnection;
    if (typeof PC === 'function') {
      const Wrapped = function (...args) {
        const pc = new PC(...args);
        peers.add(pc);
        pc.addEventListener('connectionstatechange', report);
        pc.addEventListener('signalingstatechange', report);
        const close = pc.close;
        pc.close = function () { const r = close.apply(this, arguments); peers.delete(this); report(); return r; };
        report();
        return pc;
      };
      Wrapped.prototype = PC.prototype;
      Object.setPrototypeOf(Wrapped, PC);
      window.RTCPeerConnection = Wrapped;
      if (window.webkitRTCPeerConnection) window.webkitRTCPeerConnection = Wrapped;
    }
    setInterval(report, 15000); // pistas/conexiones que terminan sin evento
  })();

  // Clic en la página: cierra las sugerencias de la barra de direcciones.
  document.addEventListener('mousedown', () => post({ t: 'page-click' }), true);

  // El DOM ya está armado: una pestaña que se recargaba puede mostrarse sin verse vacía.
  if (window.top === window) {
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', () => post({ t: 'painted' }), { once: true });
    else post({ t: 'painted' });
  }

  // Campo de usuario de un login en dos pasos (Google, Microsoft…): primero solo el correo.
  const userOnlyField = () => [...document.querySelectorAll('input')].find((i) => visible(i) && isUserInput(i) &&
    (/\busername\b/i.test(i.autocomplete) || /^(identifier|username|loginfmt|login|user|userid)$/i.test(i.name || i.id)));

  // Posición del campo en la página (px CSS = px lógicos de la ventana), para poner la burbuja al lado.
  const rectOf = (el) => { if (!el) return null; const r = el.getBoundingClientRect(); return { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) }; };
  // Al enfocar un campo de login se actualiza la posición (la página pudo moverse).
  const isLoginField = (t) => !!(t && t.tagName === 'INPUT' && (t.type === 'password' || t === userOnlyField() ||
    (isUserInput(t) && pwFields().some((p) => userFieldFor(p) === t))));
  document.addEventListener('focusin', (e) => {
    if (isLoginField(e.target)) post({ t: 'field', r: rectOf(e.target) });
  }, true);
  // Clic del usuario en un campo de login: con la bóveda bloqueada, recién ahí se pide la clave maestra
  // (no al cargar la página ni por el autofocus del sitio).
  document.addEventListener('pointerdown', (e) => {
    if (e.isTrusted && isLoginField(e.target)) post({ t: 'field', r: rectOf(e.target), click: true });
  }, true);

  // Aviso de formulario de login: una vez en el paso del usuario y otra al aparecer la contraseña
  // (en los logins en dos pasos la página no se recarga entre uno y otro).
  let announcedUser = false, announced = false, timer = 0, observer = null;
  const check = () => {
    timer = 0;
    if (announced) return;
    if (pwFields().length) {
      announced = true;
      if (observer) observer.disconnect();
      post({ t: 'login-form', step: 'password', r: rectOf(pwFields()[0]) });
    } else if (!announcedUser && userOnlyField()) {
      announcedUser = true;
      post({ t: 'login-form', step: 'user', r: rectOf(userOnlyField()) });
    }
    watchAttrs();
  };
  // Atributos (hidden/style/class) solo en páginas con login: en páginas pesadas como YouTube
  // cambian sin parar al scrollear y vigilarlos sería trabajo inútil.
  let attrs = false;
  const watchAttrs = () => {
    if (attrs || announced || !observer) return;
    if (!announcedUser && !document.querySelector('input[type=password]')) return;
    attrs = true;
    observer.disconnect();
    observer.observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ['hidden', 'style', 'class', 'type'] });
  };
  const schedule = () => { if (!timer && !announced) timer = setTimeout(check, 400); };
  const start = () => {
    observer = new MutationObserver(schedule);
    observer.observe(document.documentElement, { childList: true, subtree: true });
    window.addEventListener('popstate', schedule);
    schedule();
  };
  if (document.documentElement) start(); else document.addEventListener('DOMContentLoaded', start);

  window.__navFill = (u, p) => {
    const pw = pwFields()[0];
    const uf = pw ? userFieldFor(pw) : userOnlyField() || [...document.querySelectorAll('input')].find((i) => visible(i) && isUserInput(i));
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set;
    const put = (el, v) => {
      if (!el || v == null || v === '') return;
      el.focus();
      setter.call(el, v);
      el.dispatchEvent(new Event('input', { bubbles: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    };
    put(uf, u);
    put(pw, p);
  };
})();
