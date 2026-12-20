// Nombre de carpeta: nueva (sin old) o renombrar.
views.foldername = ({ old }) => {
  const go = () => send({ t: 'folder-save', old: old || '', name: name.value });
  const name = textField(old || '', 'Nombre de la carpeta', go, { maxLength: 60 });
  setTimeout(() => name.select(), 40);
  return card(
    head(old ? 'Renombrar carpeta' : '📁 Nueva carpeta'), name, errBox(),
    actions(btn('Cancelar', close), btn(old ? 'Guardar' : 'Crear', go, 'primary')));
};
