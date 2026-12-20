// ---------- API llamada desde Rust (App::ui_call) ----------
// Qué hacer con el resultado de una acción, además de mostrar el error si falló.
const refreshVault = (r) => { if (r.ok) send({ t: 'vault-list' }); };
const RESULTS = {
  add: refreshVault,
  delete: refreshVault,
  settings: (r) => { if (r.ok) flashSaved(); },
  'clear-data': showClearResult,
};

window.ui = {
  render(state) { S = state; render(); },
  // keep: si ya se está escribiendo, solo recupera el foco sin seleccionar (no pisar lo tecleado).
  focusAddress(keep) {
    const writing = keep && editingAddr;
    addr.focus();
    if (!writing) addr.select();
  },
  openPanel,
  suggestions(items) { sug = items; sel = 0; },
  result(r) {
    if (r.action === 'default') return showDefaultResult(r); // tiene su propio lugar para el error
    showErr(r.ok ? '' : r.error);
    RESULTS[r.action]?.(r);
  },
  importResult: showImportResult,
  vaultList: showVault,
  reveal: revealPassword,
  historyList: showHistory,
  dockHint,
  dock,
};
send({ t: 'ready' });
