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
