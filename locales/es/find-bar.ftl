## La barra que busca palabras en el documento abierto (src/find.rs).

find-bar-open = Buscar en el documento
find-bar-hint = Buscar en el documento
# $at: la que se ve, $count: cuántas hay.
find-bar-count = { $at } de { $count }
# $count: cuántas hay, sin que se vea ninguna todavía.
find-bar-total = { $count ->
    [one] { $count } resultado
   *[other] { $count } resultados
}
find-bar-none = Nada
find-bar-searching = Buscando
find-bar-no-text = Este documento no tiene texto para buscar. Puede ser un escaneo.
find-bar-everywhere = Buscar en todo
find-bar-previous = Anterior
find-bar-next = Siguiente
find-bar-close = Cerrar la búsqueda
