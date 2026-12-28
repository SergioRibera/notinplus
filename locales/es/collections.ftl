## Colecciones: piezas de otros documentos reunidas por tema.

collections-plugin-name = Colecciones
collections-plugin-description = Reúne resaltados, marcadores, notas y documentos por tema.
collections-kind-label = Colección
collections-kind-plural = Colecciones
collections-entry-subtitle = Reúne piezas de tus documentos por tema
collections-new = Nueva colección
collections-new-hint = Termodinámica, Sermones, Tesis…
collections-create = Crear
collections-topic = Tema
collections-piece-count = { $count ->
    [one] { $count } pieza
   *[other] { $count } piezas
}
collections-topic-count = { $count ->
    [one] { $count } tema
   *[other] { $count } temas
}
# $name: colección; $topic: tema dentro de ella.
collections-chip-topic = { $name }, { $topic }
# $name: colección; $piece: comienzo del texto de la pieza.
collections-chip-piece = { $name }: { $piece }
# $name: colección donde está la pieza.
collections-hit-piece = Pieza de { $name }
# $source: de dónde viene la pieza; $name: colección donde está.
collections-quoted-piece = { $source }, en { $name }
collections-empty-piece = Sin texto

## Agregar a una colección.
collections-add = Agregar
collections-action = Colección
collections-add-to = Agregar a colección
collections-search-or-create = Buscar o crear…
collections-suggested = Sugerida para esto
collections-recent = Recientes
collections-cites-this = ya usa este documento
collections-topic-hint = tema
# $name: lo que se escribió en el buscador.
collections-create-named = Crear «{ $name }»
collections-why = Por qué la guardo (opcional)
collections-saved-on-tap = Se guarda al tocar.
collections-first-hint = Escribe un nombre para crear tu primera colección.
# $name: colección.
collections-add-title = Agregar a { $name }
collections-add-search = Buscar documentos, versículos, notas…
collections-add-nothing = Nada coincide con esa búsqueda

## La página de una colección.
collections-filter-all = Todo
collections-filter-highlights = Resaltados
collections-filter-bookmarks = Marcadores
collections-filter-notes = Notas
collections-filter-documents = Documentos
collections-no-topic = Sin tema
collections-new-topic = Nuevo tema
collections-rename-topic = Cambiar nombre del tema
collections-topic-placeholder = Nombre del tema
collections-topic-empty = Este tema todavía no tiene piezas.
collections-remove-topic = Quitar tema
collections-remove-topic-hint = Sus piezas se quedan sin tema
collections-cite-topic = Citar este tema
collections-more = Más opciones
collections-empty-title = Todavía no hay piezas
collections-empty-body = Selecciona texto en un PDF, una nota o la Biblia y elige «Colección», o usa «Agregar» para buscar un documento.
collections-open-beside = Abrir al lado
collections-cite = Citar
collections-other = Agregar a otra colección
collections-move-topic = Mover a un tema
collections-note-add = Agregar nota
collections-note-edit = Editar nota
collections-note-title = Por qué la guardo
collections-remove = Quitar de la colección
collections-removed = Pieza quitada
collections-saved-copy = Copia guardada
# $source: documento que está en la papelera.
collections-source-trashed = Fuente en la papelera: { $source }

## Las colecciones en Inicio.
collections-new-card-hint = O créala al guardar tu primera pieza
collections-no-topics = Sin temas todavía
collections-none-title = Reúne lo que va junto
collections-none-body = Una colección guarda resaltados, marcadores, notas y documentos de cualquier parte, ordenados por tema.

## Relaciones entre colecciones.
collections-relate = Relacionar
collections-relate-with = Relacionar con…
# $name: una colección o un tema.
collections-relate-title = Relacionar { $name } con…
collections-relate-search = Buscar colecciones y temas…
collections-relate-nothing = No hay otra colección con la que relacionarla
collections-already-related = Ya están relacionadas
collections-related-to = Se relaciona con
collections-related-count = se relaciona con { $count }
collections-yours = Tus relaciones
collections-see-map = Ver en el mapa
collections-map = Mapa de colecciones
collections-map-short = Mapa
collections-open-related = Abrir la colección
collections-pieces = Piezas
collections-relations = Relaciones
collections-unrelated-title = Todavía no se relaciona con nada
collections-unrelated-body = Únela a otra colección para ver cómo se conectan tus temas.
collections-line-title = Relación
collections-line-gone = Esta relación ya no está.
collections-line-no-phrase = Sin frase, tócala para agregar una
collections-line-arrow = Dibujar una flecha
collections-line-invert = Invertir los extremos
collections-line-change = Editar relación
collections-line-erase = Quitar relación
collections-line-erased = Relación quitada
collections-phrase-title = Qué dice la relación
collections-phrase-placeholder = explica, contradice, viene antes de…
collections-phrase-none = Sin frase
collections-phrase-used = Se usa en
collections-phrase-basis = Es base de
collections-phrase-part = Es parte de
collections-phrase-other = Otra frase…
# $from, $to: colecciones o temas.
collections-line-plain = { $from } y { $to } se relacionan
collections-line-used = { $from } se usa en { $to }
collections-line-basis = { $from } es base de { $to }
collections-line-part = { $from } es parte de { $to }
# Sobre la línea que une dos colecciones en el mapa.
collections-over-used = se usa en
collections-over-basis = es base de
collections-over-part = es parte de
collections-over-none = + Agregar frase
# $name: la colección o el tema del otro extremo.
collections-chip-used-in = Se usa en { $name }
collections-chip-uses = Usa { $name }
collections-chip-basis-of = Es base de { $name }
collections-chip-based-on = Se basa en { $name }
collections-chip-part-of = Es parte de { $name }
collections-chip-includes = Incluye { $name }

## Relaciones que propone la app.
collections-proposed = La app propone
collections-proposed-title = ¿Relacionar estas dos?
collections-proposed-count = { $count ->
    [one] { $count } relación propuesta
   *[other] { $count } relaciones propuestas
}
collections-proposal-answered = Listo, aquí no queda nada por decidir.
# $name: una colección; $why: el motivo en pocas palabras, como "2 piezas en común".
collections-banner = Posible relación con { $name }: { $why }
# $why: el motivo en pocas palabras, como "2 piezas en común".
collections-over-proposed = propuesta: { $why }
collections-see = Ver
collections-dismiss = Descartar
collections-dismissed = No se volverá a proponer
collections-why-title = Por qué
collections-why-shared = { $count ->
    [one] Comparten { $count } pieza
   *[other] Comparten { $count } piezas
}
# $from, $to: documentos.
collections-why-cites = «{ $from }» cita a «{ $to }»
collections-why-linked = «{ $from }» y «{ $to }» están vinculados
collections-why-words = Palabras en común: { $words }
collections-short-shared = { $count ->
    [one] { $count } pieza en común
   *[other] { $count } piezas en común
}
collections-short-cites = { $count ->
    [one] un documento de una cita al de la otra
   *[other] { $count } documentos se citan
}
collections-short-words = palabras en común

## El mapa de colecciones.
# $collections, $relations: cuántas hay.
collections-map-summary = { $collections ->
    [one] { $collections } colección
   *[other] { $collections } colecciones
}, { $relations ->
    [one] { $relations } relación
   *[other] { $relations } relaciones
}
collections-map-search = Filtrar por contenido
collections-map-search-nothing = Ninguna colección tiene eso
# En la tarjeta de una colección, cuántas de sus piezas tienen lo que se busca.
collections-map-found = { $count ->
    [one] { $count } pieza lo tiene
   *[other] { $count } piezas lo tienen
}
collections-map-suggestions-hide = Ocultar las sugerencias de la app
collections-map-suggestions-show = Mostrar las sugerencias de la app
collections-map-handle-hint = Arrastra el punto para relacionar
# Sobre la línea que junta todas las relaciones de dos colecciones.
collections-over-many = { $count ->
    [one] { $count } relación
   *[other] { $count } relaciones
}
collections-map-row-hint = Arrastra el punto o usa «Relacionar con…»
# $name: la colección o el tema donde caería la línea.
collections-map-drop = Relacionar con { $name }
collections-map-drop-existing = Abrir la relación con { $name }
collections-map-same-topics = Estos temas ya están en la misma colección
collections-map-own-collection = Este tema ya es de esta colección
# $name: la colección del tema; $pieces: cuántas piezas tiene el tema.
collections-map-topic-of = Tema de { $name }, { $pieces ->
    [one] { $pieces } pieza
   *[other] { $pieces } piezas
}
collections-map-topics = Temas
collections-map-whole = Ver toda la colección
# En lugar del nombre de la colección que se está viendo, al empezar y al terminar una frase.
collections-whole-start = Toda la colección
collections-whole-end = toda la colección
collections-relate-read-only = Las dos son de solo lectura: no se pueden relacionar
