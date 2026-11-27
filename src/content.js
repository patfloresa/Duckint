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
    if (e.ctrlKey && !e.altKey && !e.shiftKey && ['t', 'w', 'l', 'h', 'j'].includes(k)) {
      e.preventDefault();
      post({ t: 'key', k });
    }
  }, true);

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

  // Clic en la página: cierra las sugerencias de la barra de direcciones.
  document.addEventListener('mousedown', () => post({ t: 'page-click' }), true);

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
