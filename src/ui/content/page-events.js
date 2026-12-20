// Clic en la página: cierra las sugerencias de la barra de direcciones.
document.addEventListener('mousedown', () => post({ t: 'page-click' }), true);

// El DOM ya está armado: una pestaña que se recargaba puede mostrarse sin verse vacía.
if (window.top === window) {
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', () => post({ t: 'painted' }), { once: true });
  else post({ t: 'painted' });
}
