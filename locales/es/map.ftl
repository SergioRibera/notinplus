## Mapa de vínculos: todos los documentos y cómo se conectan.

map-title = Mapa
map-back = Volver
map-summary = { $documents ->
    [one] { $documents } documento
   *[other] { $documents } documentos
}, { $connections ->
    [one] { $connections } conexión
   *[other] { $connections } conexiones
}
map-node-document = Documento
map-open-beside = Abrir al lado
map-link-with = Vincular con…
map-empty-title = Todavía no hay nada que mostrar
map-empty-body = Cuando crees documentos y los vincules, verás aquí cómo se conectan.
map-edge-notebook = Cuaderno
map-edge-link = Vínculo
map-edge-reference = Referencia
map-edges-notebook = Cuadernos
map-edges-link = Vínculos
map-edges-reference = Referencias

# Palabras sobre la línea entre dos documentos, vista de cerca.
map-line-notebook = cuaderno
map-line-link = vinculados
map-line-reference = { $count ->
    [one] cita
   *[other] { $count } citas
}

# En una tarjeta, vista de cerca.
map-card-folder = En { $folder }
map-card-edited = Editado { $when }
map-card-more = { $count } más

map-search = Buscar en el mapa
map-search-close = Cerrar la búsqueda
map-search-nothing = Ningún documento tiene ese nombre
map-show = Mostrar
map-show-documents = Documentos
map-show-connections = Conexiones
map-see-list = Ver como lista
map-see-map = Ver como mapa
map-tidy = Ordenar
map-tidied = Mapa ordenado
map-undo = Deshacer
map-places-failed = No se pudo guardar dónde pusiste los documentos

map-handle-hint = Arrastra el punto para vincular

map-loose = Sin conexiones
map-loose-hint = Arrastra uno al mapa para vincularlo.

map-zoom-in = Acercar
map-zoom-out = Alejar
map-zoom-level = { $percent } %
map-fit = Ver todo
map-minimap = El mapa entero

## La ficha del documento elegido.

# $kind: el tipo del documento (p. ej. "PDF"); $folder: su carpeta.
map-card-kind-folder = { $kind }, en { $folder }
map-card-notebook = Cuaderno
map-card-notebook-of = Cuaderno de
map-card-links = Vínculos
map-card-mentioned-by = Lo mencionan
map-card-mentions = Menciona
map-card-lonely = Todavía no está conectado con nada.
map-only-this = Ver solo esto
map-see-all-documents = Ver todos los documentos
map-words-notebook = su cuaderno
map-words-notebook-of = este es su cuaderno
map-words-linked = vinculado
map-words-mentioned-by = { $count ->
    [one] lo menciona una vez
   *[other] lo menciona { $count } veces
}
map-words-mentions = { $count ->
    [one] mencionado una vez
   *[other] mencionado { $count } veces
}
# $name: un documento; $words: cómo se conecta ("su cuaderno").
map-list-tie = { $name }, { $words }
map-linked = Documentos vinculados
map-already-linked = Ya están vinculados

## Exportar un mapa.
map-export = Exportar el mapa
map-export-documents = Mapa de documentos
map-export-collections = Mapa de colecciones
map-export-whole = Todo el mapa
map-export-shown = Lo que se ve ahora
map-export-shown-hint = Cortado por los bordes de la pantalla
map-export-area = Una zona
map-export-area-hint = Dibuja alrededor de las tarjetas que quieres
map-export-area-change = Cambiar
map-export-area-how = Dibuja alrededor de lo que quieres exportar, o toca las tarjetas
map-export-area-use = Usar estas
map-export-related = { $name } y sus relaciones
map-export-cards = { $count ->
    [one] { $count } tarjeta
   *[other] { $count } tarjetas
}
map-export-picked = { $count ->
    [one] { $count } tarjeta elegida
   *[other] { $count } tarjetas elegidas
}
map-export-light = Claro
map-export-dark = Oscuro
map-export-large = Es demasiado grande para una imagen de ese tamaño
map-export-large-detail = Saldrá de { $width } por { $height } píxeles. En PDF sale entero y se lee bien de cerca.
map-export-failed = No se pudo dibujar el mapa
