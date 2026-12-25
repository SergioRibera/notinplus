## Herramientas de tinta del lienzo: barra, ajuste del pincel, barra del
## lazo, capas y zoom (src/ink.rs).

ink-tool-pen = Pluma
ink-tool-pencil = Lápiz
ink-tool-marker = Rotulador
ink-tool-highlighter = Resaltador
ink-tool-eraser = Goma
ink-tool-shapes = Formas
ink-tool-lasso = Lazo
ink-tool-text = Texto
ink-tool-image = Imagen
ink-tool-select-text = Seleccionar texto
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
ink-pressure-linear = Lineal
ink-pressure-soft = Suave
ink-pressure-hard = Dura
ink-tip = Punta
ink-tip-round = Redonda
ink-tip-bevel = Bisel
ink-erases = Borra
ink-erase-point = Punto
ink-erase-stroke = Trazo
ink-shape = Forma
ink-shape-line = Línea
ink-shape-dashed = Guiones
ink-shape-arrow = Flecha
ink-shape-rect = Rect.
ink-shape-circle = Círculo
ink-shape-triangle = Triángulo
ink-lasso-duplicate = Duplicar
ink-lasso-beautify = Embellecer
ink-lasso-original = Original
ink-lasso-delete = Borrar
ink-lasso-layer-up = Subir capa
ink-lasso-layer-down = Bajar capa
ink-lasso-layer-none = No hay otra capa hacia ese lado
ink-zoom-reset = Volver al 100 %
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
ink-bookmark = Punto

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
