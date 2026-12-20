// Redibuja la barra con el estado `S`. Cada parte sabe dibujar lo suyo.
let pendingRender = false, lastActiveId = null;
function render() {
  if ((drag && drag.active) || settling) { pendingRender = true; return; } // no rehacer la barra en pleno arrastre
  const active = activeTab(), id = active ? active.id : null, switched = id !== lastActiveId;
  lastActiveId = id;
  applyAccent((S.settings || {}).accent);
  renderTabs(active, switched);
  renderWindow();
  renderAddress(active, switched);
  renderButtons();
  renderBookmarkBar();
  refreshPanel();
}
// Lo que se dejó de dibujar durante un arrastre.
function flushRender() {
  if (pendingRender) { pendingRender = false; render(); }
}
