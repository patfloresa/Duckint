// Pestaña nueva: el pato al centro. Corre una vez sobre about:blank; el fondo es el del tema.
if (location.href === 'about:blank' && document.body && !document.body.childNodes.length) {
  document.body.style.cssText = 'margin:0;height:100vh;display:grid;place-items:center;overflow:hidden;user-select:none';
  const logo = new Image();
  logo.src = 'data:image/webp;base64,%LOGO%'; // lo pone Rust (start_js)
  logo.alt = 'Duckint';
  logo.draggable = false;
  logo.style.width = 'min(240px, 45vmin)';
  document.body.append(logo);
}
