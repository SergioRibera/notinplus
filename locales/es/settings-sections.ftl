## Pantalla de Ajustes: nombres de sección, búsqueda y navegación (src/screens/settings.rs).

settings-section-appearance = Apariencia
settings-section-pen = Lápiz y escritura
settings-section-notes = Notas
settings-section-library = Biblioteca
settings-section-devices = Dispositivos
settings-section-plugins = Plugins
settings-section-about = Acerca de

# Palabras separadas por comas que encuentran cada sección desde la búsqueda.
settings-keywords-appearance = tema, noche, día, sepia, contraste, oled, color, acento, texto, tamaño, movimiento, oscuro, claro, idioma
settings-keywords-pen = dedo, palma, doble toque, goma, escritura, embellecer, figuras, lápiz, pen, stylus, pincel, pinceles, grosor, resaltador, predeterminado, color
settings-keywords-notes = markdown, formato, referencias, al lado, marcas, citas
settings-keywords-library = papelera, exportar, importar, espacio, copia, backup, días, almacenamiento, atajos, recientes
settings-keywords-devices = vincular, sincronizar, código, qr, escanear, enlace, servidor, nombre, dispositivo
settings-keywords-plugins = instalar, plugin, extensiones, biblia, pdf
settings-keywords-about = versión, licencias, carpeta, datos, actualizaciones, diagnóstico, depurar, sismo, rendimiento

settings-search-placeholder = Buscar un ajuste
# $query: lo que escribió la persona.
settings-search-empty = Ningún ajuste coincide con «{ $query }»
settings-section-sessions = Compartir
settings-keywords-sessions = sesión, sesiones, compartir, invitación, carpeta compartida, rol, aprobar, personas, colaborar
settings-section-apps = Otras apps
settings-keywords-apps = apps, acciones, asistente, claude, agente, ia, permiso, acceso, línea de comandos, terminal, scripts, lanzador
settings-group-app = La app
settings-group-data = Tus datos
settings-group-extend = Extender
settings-stays-here = Solo en este dispositivo
settings-value-on = Activado
settings-value-off = Desactivado
settings-search-settings = { $count ->
    [one] { $count } ajuste
   *[other] { $count } ajustes
}
settings-search-sections = { $count ->
    [one] { $count } sección
   *[other] { $count } secciones
}
settings-search-now = { $section }. Ahora: { $value }
settings-summary-appearance = { $theme }, texto { $size }
settings-summary-pen-automatic = El dedo dibuja en automático
settings-summary-pen-always = El dedo siempre dibuja
settings-summary-pen-never = El dedo no dibuja
settings-summary-library = { $size } usados
settings-summary-devices = { $count ->
    [0] Ninguno vinculado
    [one] { $count } vinculado
   *[other] { $count } vinculados
}
settings-summary-sharing-viewer = Quien entra puede mirar
settings-summary-sharing-editor = Quien entra puede editar
settings-summary-sharing-co-organizer = Quien entra organiza contigo
settings-summary-plugins = { $count ->
    [one] { $count } activo
   *[other] { $count } activos
}
settings-summary-apps-on = Te piden permiso
settings-summary-apps-off = No usan la biblioteca
