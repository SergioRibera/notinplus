## Mesa: paneles con pestañas, el panel del documento y la paleta de comandos.

mesa-draft-discarded = Borrador descartado
# $count: borradores con algo escrito en el panel que se cierra.
mesa-draft-save = { $count ->
    [one] Guardar borrador
   *[other] Guardar { $count } borradores
}
# $date: día y mes en que se guardó el borrador (p. ej. "29/10").
mesa-draft-name = Borrador del { $date }
# $name: nombre con el que se guardó el borrador.
mesa-draft-saved = «{ $name }» guardado
mesa-failed-title = No se pudo abrir la mesa
mesa-gone-title = Esta mesa ya no existe
mesa-gone-body = Se borró en este u otro dispositivo.
mesa-go-home = Ir al inicio

mesa-bar-back-home = Volver al inicio
# $count: personas trabajando ahora en los documentos de esta mesa.
mesa-bar-people = { $count ->
    [one] { $count } persona en la mesa
   *[other] { $count } personas en la mesa
}
mesa-more-actions = Más acciones

mesa-tab-close = Cerrar pestaña
mesa-tab-gone = Ya no está
mesa-tab-draft = Borrador
mesa-tab-annotation = Anotación
mesa-pane-other = Otro panel
mesa-pane-close = Cerrar el panel
# $count: pestañas que tenía el panel.
mesa-pane-closed = Panel cerrado con { $count ->
    [one] { $count } pestaña
   *[other] { $count } pestañas
}
mesa-pane-empty-title = Panel vacío
mesa-pane-empty-body = Abre aquí un documento o un borrador para escribir rápido.
mesa-pane-open-document = Abrir documento

mesa-notice-this-document = Este documento
mesa-notice-offline = Sin conexión. Sigues trabajando; se sincroniza al volver.
# $owner: nombre de quien organiza la sesión compartida.
mesa-notice-read-only = Solo puedes mirar. { $owner } organiza esta sesión.
mesa-notice-trashed = «{ $name }» está en la papelera
# $days: días que faltan para que se borre solo.
mesa-notice-trashed-days = «{ $name }» está en la papelera. { $days ->
    [one] { $days } día más
   *[other] { $days } días más
}
mesa-notice-restore = Restaurar
mesa-notice-gone = { $name } se borró para siempre en otro dispositivo.

mesa-cmd-draft-here = Borrador en este panel
mesa-cmd-notebook = { -notebook }
mesa-cmd-link-with = Vincular con…
mesa-cmd-share = Compartir…
mesa-cmd-export = Exportar…
mesa-cmd-edit = Editar…
mesa-cmd-link-map = Mapa de vínculos
mesa-cmd-new-desk = Nueva mesa

mesa-palette-placeholder = Busca o haz algo… («/pdf» filtra por tipo)
# $query: lo que escribió el usuario.
mesa-palette-no-results = Nada con «{ $query }»
# $kinds: nombre en plural de un tipo de documento (p. ej. "PDF").
mesa-palette-only-kind = Solo { $kinds }
mesa-palette-actions = Acciones
mesa-palette-recent = Recientes
mesa-palette-documents = Documentos
mesa-palette-document = Documento

mesa-panel-contents = Contenido
mesa-panel-bookmarks = Marcadores
mesa-panel-links = Vínculos
mesa-panel-search-contents = Buscar en el contenido
mesa-panel-search-bookmarks = Buscar marcadores
mesa-panel-bookmarks-all = Todos
# $n: cuál de los colores, desde el primero.
mesa-panel-bookmarks-color = Color { $n }
mesa-panel-bookmarks-empty = Sin marcadores. Mantén pulsado sobre el texto o la hoja para marcar.
mesa-panel-none-title = Elige un documento
mesa-panel-none-body = El panel muestra el documento del panel enfocado.

mesa-links-notebooks = Cuadernos
mesa-links-notebooks-empty = Todavía no hay cuadernos.
mesa-links-new-notebook = Nuevo cuaderno
mesa-links-linked = Vinculados
mesa-links-linked-empty = No está vinculado con nada.
mesa-links-mentions = Lo mencionan
mesa-links-mentions-empty = Ningún documento lo cita todavía.

mesa-outline-collapse = Contraer
mesa-outline-expand = Expandir
mesa-outline-empty = Este documento no tiene índice.
mesa-outline-no-match = Nada con ese nombre.
# $owner: quien organiza.
mesa-notice-paused = { $owner } no está. La sesión sigue cuando vuelva.
mesa-notice-see-session = Ver sesión
mesa-bar-options = Cambiar de mesa
mesa-bar-share = Compartir mesa
mesa-bar-save = Guardar como mesa
mesa-open-desk-hint = Aquí queda lo que vas abriendo. Guárdalo como mesa si quieres volver a este grupo.
mesa-landed-tab = No cabe otro panel: se abrió como pestaña
mesa-landed-beside = No cabe abajo: se abrió al lado
mesa-landed-below = No cabe al lado: se abrió abajo
mesa-tab-new = Abrir otro documento
mesa-ghost-tab = Se abre como pestaña
mesa-ghost-beside = Se abre al lado
mesa-ghost-below = Se abre abajo
mesa-open-as-tab = Como pestaña
mesa-open-beside = Al lado
mesa-open-below = Abajo
mesa-lands-tab = No cabe otro panel: se abrirá como pestaña.
mesa-lands-beside = No cabe abajo: se abrirá al lado.
mesa-lands-below = No cabe al lado: se abrirá abajo.
mesa-open-create = Crear
# $name: lo que escribió el usuario.
mesa-open-create-named = Crear «{ $name }»
mesa-open-already = Abierto en esta mesa
mesa-open-key-open = abre
mesa-open-key-place = cambia el destino
mesa-menu-tab = Pestaña
mesa-menu-pane = Panel
mesa-menu-open-beside = Abrir al lado…
mesa-menu-open-below = Abrir abajo…
mesa-menu-duplicate-view = Duplicar vista
mesa-menu-move-pane = Mover a otro panel…
mesa-menu-move-desk = Mover a otra mesa…
mesa-menu-close-others = Cerrar las demás
mesa-menu-next-pane = Ir al siguiente panel
mesa-pane-map-here = Está aquí
# $title: nombre de la mesa.
mesa-tab-moved = Movido a «{ $title }»
mesa-tab-moved-go = Ir
mesa-drop-tab = Agregar a este panel
# $title: documento que muestra el panel.
mesa-drop-left = Abrir a la izquierda de { $title }
# $title: documento que muestra el panel.
mesa-drop-right = Abrir a la derecha de { $title }
# $title: documento que muestra el panel.
mesa-drop-top = Abrir arriba de { $title }
# $title: documento que muestra el panel.
mesa-drop-bottom = Abrir abajo de { $title }
mesa-missing-remove = Quitar de la mesa
mesa-bar-search = Buscar o hacer algo
mesa-document-panel = Índice
mesa-panel-sheet-title = Índice
# $count: documentos abiertos en la mesa.
mesa-bar-opened = Abiertos: { $count }
mesa-opened-title = Abiertos
mesa-opened-another = Abrir otro
mesa-opened-hint = Desliza una fila para cerrarla. Se puede deshacer.
mesa-opened-none = No hay nada abierto.
# $title: documento de la pestaña.
mesa-tab-closed = Se cerró «{ $title }»
mesa-menu-share-desk = Compartir mesa…
mesa-menu-save-desk = Guardar como mesa…
mesa-palette-within = En este documento
# $text: lo que se escribió. $name: el documento.
mesa-palette-within-row = Buscar «{ $text }» en { $name }
