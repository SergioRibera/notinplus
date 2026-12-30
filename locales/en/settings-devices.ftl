## Settings › Devices, the Link device modal and the Scan or paste link sheet
## (src/screens/settings/devices.rs).

settings-devices-this-device = This device
settings-devices-linked = Linked
settings-devices-linked-empty = You haven't linked another device yet. Your documents sync between linked devices.
settings-devices-linked-offline = Offline. Linked: { $since }.
settings-devices-remove = Remove
settings-devices-link-another = Link another device
settings-devices-scan-or-paste = Scan or paste link
settings-devices-sync = Sync
settings-devices-server = Server
settings-devices-server-placeholder = relay.example.com:7400/key
# $address: host and port of the relay server.
settings-devices-server-online = { $address }, connected
settings-devices-server-offline = { $address }, offline
settings-devices-server-unresolved = { $address }: that name was not found
settings-devices-server-no-answer = { $address }: not answering
settings-devices-server-none = None, same network only. With a server they also sync from different networks.

settings-devices-pairing-title = Link device
settings-devices-pairing-show-code = Show my code
settings-devices-pairing-have-code = I have a code
settings-devices-pairing-preparing = Preparing the code…
settings-devices-pairing-show-hint = On the other device, open Settings › Devices › Scan or paste link, or choose “I have a code”.
# $time: minutes and seconds left, like 4:59.
settings-devices-pairing-renews = Renews in { $time }
settings-devices-pairing-lan-only = Without a server, this only links devices on the same network.
settings-devices-pairing-copy-link = Copy link
settings-devices-link-copied = Link copied
settings-devices-pairing-enter-hint = Choose the device showing the code and type its six digits.
settings-devices-pairing-searching = Looking for devices on this network…
settings-devices-pairing-code = Code
settings-devices-pairing-linking = Linking…
settings-devices-pair-rejected = The code doesn't match. Check it on the other device.
settings-devices-pair-unreachable = We couldn't reach that device. Keep its code open; if you're not on the same network, it needs a server in Settings › Devices.
# $name: the other device's name.
settings-devices-paired = Linked with { $name }
settings-devices-paired-hint = Your documents will sync whenever both are connected.

# $title: shared document title.
settings-devices-link-join-title = “{ $title }”
# $owner: name of who shared it.
settings-devices-link-join-from = Invitation from { $owner }
settings-devices-link-join = Join
settings-devices-link-pair-hint = Link this device
settings-devices-link-pair = Link
settings-devices-link-document = Link to a document
settings-devices-link-document-hint = Opens in your library if you have it
settings-devices-scan-qr = Scan a QR code
settings-devices-scan-prompt = Point at the other device's code
# $reason is a sentence saying why the camera could not scan.
settings-devices-scan-error = { $reason } You can paste the link instead.
settings-devices-clipboard-link = There's a copied link
settings-devices-clipboard-use = Use
settings-devices-paste-label = Or paste the link
settings-devices-link-unknown = That link isn't from NotIn Plus or it has expired.
settings-devices-link-unknown-hint = Ask for a new one: invitations and codes last a few minutes.
settings-devices-link-already-in = You are already in this session
settings-devices-you = How others see you
settings-devices-seen-as = In a session you show up as “{ $name }, { $device }”.
settings-devices-seen-as-device = In a session you show up as “{ $device }”.
settings-devices-linked-lan = Connected on the same network. Linked: { $since }.
settings-devices-linked-direct = Connected directly from another network. Linked: { $since }.
settings-devices-linked-relay = Connected through the server. Linked: { $since }.
