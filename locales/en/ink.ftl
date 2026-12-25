## Canvas ink tools: the dock, brush tuning, lasso bar, layers and zoom
## (src/ink.rs).

ink-tool-pen = Pen
ink-tool-pencil = Pencil
ink-tool-marker = Marker
ink-tool-highlighter = Highlighter
ink-tool-eraser = Eraser
ink-tool-shapes = Shapes
ink-tool-lasso = Lasso
ink-tool-text = Text
ink-tool-image = Image
ink-tool-select-text = Select text
ink-dock-hold-to-pan = Move (press and hold)
ink-color = Color
ink-undo = Undo
ink-redo = Redo
ink-more-tools = More tools
ink-layers = Layers
ink-beautify = Beautify handwriting
ink-tools-title = Tools
ink-size = Size
ink-pressure = Pressure
ink-pressure-linear = Linear
ink-pressure-soft = Soft
ink-pressure-hard = Hard
ink-tip = Tip
ink-tip-round = Round
ink-tip-bevel = Bevel
ink-erases = Erases
ink-erase-point = Point
ink-erase-stroke = Stroke
ink-shape = Shape
ink-shape-line = Line
ink-shape-dashed = Dashed
ink-shape-arrow = Arrow
ink-shape-rect = Rect.
ink-shape-circle = Circle
ink-shape-triangle = Triangle
ink-lasso-duplicate = Duplicate
ink-lasso-beautify = Beautify
ink-lasso-original = Original
ink-lasso-delete = Delete
ink-lasso-layer-up = Layer up
ink-lasso-layer-down = Layer down
ink-lasso-layer-none = No layer that way to move it to
ink-zoom-reset = Back to 100%
# $percent: zoom level as a whole number.
ink-zoom-percent = { $percent }%
ink-layer-strokes = { $count ->
    [one] { $count } stroke
   *[other] { $count } strokes
}
ink-layer-toggle-visible = Show or hide
ink-layer-lock = Lock
ink-layer-new = New layer
ink-layer-delete = Delete layer
ink-layer-name = Name
ink-layer-up = Move layer up
ink-layer-down = Move layer down
ink-layer-hint = The selected layer gets what you write.
ink-bookmark = Point

## An edit on a layer that takes none (src/app.rs).
# What a layer is called; new ones are "Layer 1".
ink-layer = Layer
# $layer: a layer the person named.
ink-layer-named = The layer { $layer }
# $layer: "Layer 1", or ink-layer-named.
ink-layer-hidden = { $layer } is hidden
ink-layer-show = Show
# $layer: "Layer 1", or ink-layer-named.
ink-layer-locked = { $layer } is locked
ink-layer-unlock = Unlock
