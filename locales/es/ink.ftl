## Herramientas de tinta del lienzo: barra, ajuste del pincel, barra del
## lazo, capas y zoom (src/ink.rs).

ink-tool-pen = Pluma
ink-tool-pencil = Lápiz
ink-tool-marker = Rotulador
ink-tool-highlighter = Resaltar
ink-tool-eraser = Goma
ink-tool-shapes = Figuras
ink-tool-text = Texto
ink-tool-image = Imagen
ink-dock-hold-to-pan = Mover (mantén presionado)
ink-color = Color
ink-undo = Deshacer
ink-redo = Rehacer
ink-more-tools = Más herramientas
ink-layers = Capas
ink-beautify = Embellecer escritura
ink-tools-title = Herramientas
ink-size = Grosor
ink-pressure = Presión
ink-pressure-linear = Normal
ink-pressure-soft = Suave
ink-pressure-hard = Fuerte
ink-line = Trazo
ink-line-hand = A mano
ink-line-straight = Recto
ink-tip = Punta
ink-tip-round = Redonda
ink-tip-bevel = Bisel
ink-erases = Borra
ink-erase-point = Punto
ink-erase-stroke = Trazo
ink-shape = Figura
ink-shape-line = Línea
ink-shape-dashed = Guiones
ink-shape-arrow = Flecha
ink-shape-rect = Rectángulo
ink-shape-circle = Círculo
ink-shape-triangle = Triángulo
ink-zoom-percent = { $percent } %
ink-layer-strokes = { $count ->
    [one] { $count } trazo
   *[other] { $count } trazos
}
ink-layer-toggle-visible = Mostrar u ocultar
ink-layer-lock = Bloquear
ink-layer-new = Nueva capa
ink-layer-delete = Borrar capa
ink-layer-name = Nombre
ink-layer-up = Subir capa
ink-layer-down = Bajar capa
ink-layer-hint = La capa elegida recibe lo que escribes.

## An edit on a layer that takes none (src/app.rs).
# What a layer is called; new ones are "Capa 1".
ink-layer = Capa
# $layer: a layer the person named.
ink-layer-named = La capa { $layer }
# $layer: "Capa 1", or ink-layer-named.
ink-layer-hidden = { $layer } está oculta
ink-layer-show = Mostrar
# $layer: "Capa 1", or ink-layer-named.
ink-layer-locked = { $layer } está bloqueada
ink-layer-unlock = Desbloquear

ink-tool-select = Seleccionar
ink-tool-write = Escribir
ink-tool-point = Punto
ink-tool-pdf-text = Texto del PDF
ink-type = Tipo
ink-color-more = Más colores
ink-copy = Copiar
ink-cut = Cortar
ink-copied-drawing = Dibujo copiado
ink-copied-texts = { $n ->
    [one] Texto copiado
   *[other] { $n } textos copiados
}
ink-copied-pictures = { $n ->
    [one] Imagen copiada
   *[other] { $n } imágenes copiadas
}
ink-copied-mixed = Selección copiada
ink-cut-drawing = Dibujo cortado
ink-cut-texts = { $n ->
    [one] Texto cortado
   *[other] { $n } textos cortados
}
ink-cut-pictures = { $n ->
    [one] Imagen cortada
   *[other] { $n } imágenes cortadas
}
ink-cut-mixed = Selección cortada
ink-paste = Pegar
ink-duplicate = Duplicar
ink-delete = Borrar
ink-more = Más
ink-selection-beautify = Embellecer
ink-selection-original = Volver al original
ink-change-layer = Cambiar de capa
ink-drop-point = Poner un punto
ink-select-all = Seleccionar todo
ink-zoom = Zoom
ink-zoom-all = Ver todo
ink-zoom-selection = Ver la selección
ink-zoom-real = Tamaño real, 100 %
# $key: the key pressed with Ctrl, as "V".
ink-key-ctrl = Ctrl { $key }
# $key: the key pressed with Shift, as "1".
ink-key-shift = Mayús { $key }

## Points and zones.
ink-cite = Citar
ink-cite-zone = Citar esta zona
ink-cite-point = Citar este punto
ink-cite-copy = Copiar cita
ink-cite-paste = Pégala en cualquier nota, tablero o colección.
ink-place-name = Nombre
ink-place-name-hint = Sin nombre
ink-place-note = Nota
ink-places-hide = Ocultar puntos y zonas
ink-places-show = Mostrar puntos y zonas
ink-choose-title = Elegir en el lienzo
ink-choose-hint = Toca un sitio o encierra una parte
ink-choose-hint-read-only = Toca un punto o una zona
ink-choose-zone = Citar zona
ink-choose-point = Citar punto
ink-choose-failed = No se pudo usar este lienzo

## Finding words on the canvas.
ink-find = Buscar palabras
ink-find-hint = Buscar en el lienzo
# $at: the one that shows, $count: how many there are.
ink-find-count = { $at } de { $count }
ink-find-none = Nada
ink-find-previous = Anterior
ink-find-next = Siguiente
ink-find-close = Cerrar la búsqueda
