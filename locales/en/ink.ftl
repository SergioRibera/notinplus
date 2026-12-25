## Canvas ink tools: the dock, brush tuning, lasso bar, layers and zoom
## (src/ink.rs).

ink-tool-pen = Pen
ink-tool-pencil = Pencil
ink-tool-marker = Marker
ink-tool-highlighter = Highlight
ink-tool-eraser = Eraser
ink-tool-shapes = Shapes
ink-tool-text = Text
ink-tool-image = Image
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
ink-pressure-linear = Normal
ink-pressure-soft = Soft
ink-pressure-hard = Firm
ink-line = Line
ink-line-hand = Freehand
ink-line-straight = Straight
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
ink-shape-rect = Rectangle
ink-shape-circle = Circle
ink-shape-triangle = Triangle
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

ink-tool-select = Select
ink-tool-write = Write
ink-tool-point = Point
ink-tool-pdf-text = PDF text
ink-type = Type
ink-color-more = More colors
ink-copy = Copy
ink-cut = Cut
ink-copied-drawing = Drawing copied
ink-copied-texts = { $n ->
    [one] Text copied
   *[other] { $n } texts copied
}
ink-copied-pictures = { $n ->
    [one] Image copied
   *[other] { $n } images copied
}
ink-copied-mixed = Selection copied
ink-cut-drawing = Drawing cut
ink-cut-texts = { $n ->
    [one] Text cut
   *[other] { $n } texts cut
}
ink-cut-pictures = { $n ->
    [one] Image cut
   *[other] { $n } images cut
}
ink-cut-mixed = Selection cut
ink-paste = Paste
ink-duplicate = Duplicate
ink-delete = Delete
ink-more = More
ink-selection-beautify = Beautify
ink-selection-original = Back to original
ink-change-layer = Change layer
ink-drop-point = Drop a point
ink-select-all = Select all
ink-zoom = Zoom
ink-zoom-all = See everything
ink-zoom-selection = See the selection
ink-zoom-real = Real size, 100%
# $key: the key pressed with Ctrl, as "V".
ink-key-ctrl = Ctrl { $key }
# $key: the key pressed with Shift, as "1".
ink-key-shift = Shift { $key }

## Points and zones.
ink-cite = Cite
ink-cite-zone = Cite this zone
ink-cite-point = Cite this point
ink-cite-copy = Copy citation
ink-cite-paste = Paste it in any note, board or collection.
ink-place-name = Name
ink-place-name-hint = No name
ink-place-note = Note
ink-places-hide = Hide points and zones
ink-places-show = Show points and zones
ink-choose-title = Choose on the canvas
ink-choose-hint = Tap a spot or circle a part
ink-choose-hint-read-only = Tap a point or a zone
ink-choose-zone = Cite zone
ink-choose-point = Cite point
ink-choose-failed = This canvas could not be used

## Finding words on the canvas.
ink-find = Find words
ink-find-hint = Search the canvas
# $at: the one that shows, $count: how many there are.
ink-find-count = { $at } of { $count }
ink-find-none = Nothing
ink-find-previous = Previous
ink-find-next = Next
ink-find-close = Close the search
