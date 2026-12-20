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
