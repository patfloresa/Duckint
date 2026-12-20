// Último estado que mandó Rust (App::render).
let S = { tabs: [], url: '', bookmarks: [], vault: 'none', creds: [], downloads: [], settings: {}, engines: [] };
const activeTab = () => S.tabs.find((t) => t.active);
// Marcadores sin carpeta (o con una que ya no existe): van sueltos en la barra.
const looseBookmarks = () => S.bookmarks.filter((b) => !b.folder || !(S.folders || []).includes(b.folder));
