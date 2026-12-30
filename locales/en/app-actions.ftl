## What other apps do with the library, and what they ask for
## (src/app_actions/, src/screens/settings/apps.rs).

# $name: a folder.
app-actions-offer-folder = Folder { $name } and everything in it
app-actions-offer-library = The whole library
# $name: a document; $count: devices of other people that have it.
app-actions-offer-shared = { $name } (shared: { $count ->
    [one] one other device sees the changes
   *[other] { $count } other devices see the changes
})

# $client: the name an app gives itself.
app-actions-ask-read = “{ $client }” wants to read
app-actions-ask-change = “{ $client }” wants to read and change
app-actions-ask-run = “{ $client }” wants to do this
app-actions-ask-hint = Choose what you let it use. Other apps give themselves their name, so say no if you did not ask for anything.
app-actions-deny = Do not allow
app-actions-allow-once = Only this time
app-actions-allow-always = Always
app-actions-someone = Another app

# $client: an app; $name: a document.
app-actions-created = { $client } created “{ $name }”
app-actions-changed = { $client } changed “{ $name }”
app-actions-trashed = { $client } moved “{ $name }” to the trash
app-actions-go-back = Go back
app-actions-went-back = It is as it was before other apps changed it
app-actions-cannot-go-back = It could not go back

settings-apps-access = Access
settings-apps-enabled = Let other apps use the library
settings-apps-enabled-hint = Launchers, scripts and assistants such as Claude can look for documents, read them and change them. They ask you first.
settings-apps-command-line = Let the command line use everything
# $command: how it is run.
settings-apps-command-line-hint = Without a question. Any program that you run can use it with “{ $command }”.
settings-apps-forget = Forget what you allowed
settings-apps-forget-hint = Each app asks again. Your desktop keeps on its own what you allowed there.
settings-apps-forgotten = Each app will ask again
settings-apps-edited = What other apps changed
settings-apps-edited-hint = You can go back to how each note and collection was before, for 30 days. What you changed in it since then is lost.
settings-apps-edited-empty = No other app changed a note or a collection.
# $client: an app; $when: how long ago.
settings-apps-edited-meta = { $client }, { $when }
settings-apps-keep = Keep it
settings-apps-save-failed = The change could not be saved
settings-apps-permissions = Permissions
settings-apps-forget-action = Forget
