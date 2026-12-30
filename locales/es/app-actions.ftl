## Lo que otras apps hacen con la biblioteca, y lo que piden
## (src/app_actions/, src/screens/settings/apps.rs).

# $name: una carpeta.
app-actions-offer-folder = Carpeta { $name } y todo lo que tiene
app-actions-offer-library = Toda la biblioteca
# $name: un documento; $count: dispositivos de otras personas que lo tienen.
app-actions-offer-shared = { $name } (compartido: { $count ->
    [one] otro dispositivo ve los cambios
   *[other] otros { $count } dispositivos ven los cambios
})

# $client: el nombre que se da una app.
app-actions-ask-read = «{ $client }» quiere leer
app-actions-ask-change = «{ $client }» quiere leer y cambiar
app-actions-ask-run = «{ $client }» quiere hacer esto
app-actions-ask-hint = Elige qué le dejas usar. Cada app se pone su propio nombre: si no pediste nada, no lo permitas.
app-actions-deny = No permitir
app-actions-allow-once = Solo esta vez
app-actions-allow-always = Siempre
app-actions-someone = Otra app

# $client: una app; $name: un documento.
app-actions-created = { $client } creó «{ $name }»
app-actions-changed = { $client } cambió «{ $name }»
app-actions-trashed = { $client } movió «{ $name }» a la papelera
app-actions-go-back = Volver atrás
app-actions-went-back = Quedó como estaba antes de que otras apps lo cambiaran
app-actions-cannot-go-back = No se pudo volver atrás

settings-apps-access = Acceso
settings-apps-enabled = Dejar que otras apps usen la biblioteca
settings-apps-enabled-hint = Lanzadores, scripts y asistentes como Claude pueden buscar, leer y cambiar documentos. Antes te piden permiso.
settings-apps-command-line = Dejar que la línea de comandos use todo
# $command: cómo se ejecuta.
settings-apps-command-line-hint = Sin preguntar. Cualquier programa que ejecutes puede usarla con «{ $command }».
settings-apps-forget = Olvidar lo que permitiste
settings-apps-forget-hint = Cada app vuelve a preguntar. Lo que permitiste en tu escritorio se guarda ahí.
settings-apps-forgotten = Cada app va a volver a preguntar
settings-apps-edited = Lo que cambiaron otras apps
settings-apps-edited-hint = Durante 30 días puedes volver a cómo estaba cada nota y cada colección. Se pierde lo que cambiaste después.
settings-apps-edited-empty = Ninguna otra app cambió una nota ni una colección.
# $client: una app; $when: hace cuánto.
settings-apps-edited-meta = { $client }, { $when }
settings-apps-keep = Dejar así
settings-apps-save-failed = No se pudo guardar el cambio
settings-apps-permissions = Permisos
settings-apps-forget-action = Olvidar
