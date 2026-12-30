## Settings screen: section names, search and navigation (src/screens/settings.rs).

settings-section-appearance = Appearance
settings-section-pen = Pen and handwriting
settings-section-notes = Notes
settings-section-library = Library
settings-section-devices = Devices
settings-section-plugins = Plugins
settings-section-about = About

# Comma-separated words that find each section from the search.
settings-keywords-appearance = theme, night, day, sepia, contrast, oled, color, accent, text, size, motion, dark, light, language
settings-keywords-pen = finger, palm, double tap, eraser, handwriting, beautify, shapes, pen, stylus, brush, brushes, thickness, highlighter, default, color
settings-keywords-notes = markdown, format, references, beside, marks, quotes
settings-keywords-library = trash, export, import, space, copy, backup, days, storage, shortcuts, recent
settings-keywords-devices = link, sync, code, qr, scan, server, name, device, pairing
settings-keywords-plugins = install, plugin, extensions, bible, pdf
settings-keywords-about = version, licenses, folder, data, updates, diagnostics, debug, sismo, performance

settings-search-placeholder = Search settings
# $query: what the person typed.
settings-search-empty = No settings match “{ $query }”
settings-section-sessions = Sharing
settings-keywords-sessions = session, sessions, share, invitation, shared folder, role, approve, people, collaborate
settings-section-apps = Other apps
settings-keywords-apps = apps, actions, assistant, claude, agent, ai, permission, access, command line, terminal, scripts, launcher
settings-group-app = The app
settings-group-data = Your data
settings-group-extend = Extend
settings-stays-here = Only on this device
settings-value-on = On
settings-value-off = Off
settings-search-settings = { $count ->
    [one] { $count } setting
   *[other] { $count } settings
}
settings-search-sections = { $count ->
    [one] { $count } section
   *[other] { $count } sections
}
settings-search-now = { $section }. Now: { $value }
settings-summary-appearance = { $theme }, { $size } text
settings-summary-pen-automatic = Your finger draws on automatic
settings-summary-pen-always = Your finger always draws
settings-summary-pen-never = Your finger does not draw
settings-summary-library = { $size } used
settings-summary-devices = { $count ->
    [0] None linked
   *[other] { $count } linked
}
settings-summary-sharing-viewer = Whoever joins can look
settings-summary-sharing-editor = Whoever joins can edit
settings-summary-sharing-co-organizer = Whoever joins organizes with you
settings-summary-plugins = { $count } on
settings-summary-apps-on = They ask you first
settings-summary-apps-off = They do not use the library
