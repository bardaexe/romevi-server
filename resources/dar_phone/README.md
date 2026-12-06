# Leonida phone backend and interim QA panel

Original GPL-3.0-or-later Lua 5.4 implementation for Leonida. Start `dar_core`
and `dar_phone` with a matching client build. The requested final surface is
the original GTA6 phone with server apps integrated; that app bridge remains
under investigation. The separate bitmap panel is only an interim backend QA
surface, disabled by default. With `DARNER_ROLEPLAY_PHONE_QA=1`, P opens it
after a Roleplay character has entered; M continues to open the native map.
Mouse clicks, Tab, Enter, encoded keyboard text and Escape use the existing
client input/capture ABI. The phone owns no HTML renderer or NUI callbacks.

Bank shows the selected character's cash/bank accounts. Transfers require a
connected, ready recipient and persist both balances in one SQLite transaction.
Messages also reach offline registered numbers. Contacts can be saved, updated,
removed, and selected to compose a message. Work shows the current job and
toggles duty. Info shows the character's number. There are no calls, camera,
custom wallpaper or skin controls in this implementation.

Numbers, per-character contacts and bounded mailboxes live in the server's
existing framework SQLite file. Account identifiers never enter phone replies.
The host authenticates `source`; clients cannot select the owner or money
balance. Requests enforce readiness, bounds, known numbers and a per-source
cooldown. One request returns four messages/eight contacts to stay inside the
4096-byte protocol event limit. No owner save or local account file is used.
`config.lua` can require a registered inventory item; by default every selected
character has a device. No items or balances are granted by the phone.

Reference inspected: [SixM telefono 0.1.0](https://vicesixm.com/resources/sixm-telefono),
download SHA256 `084ec9c91ae5d203c6d11a887a071569c3cf2952caa4446f34f1e7c632e292cd`.
That archive contains SixM-specific `sixm.importa`, events, UI and key APIs,
depends on `sixm-rp`/`sixm-base`, and supplies no license file or license grant.
No reference Lua, HTML, CSS, JS or artwork is redistributed here. This is a
feature-oriented original implementation over Leonida's real SDK interfaces,
not an unmodified SixM/FiveM resource or a pixel-matched UI port.

Source integration and automated logic tests do not establish native input,
rendering, multiplayer/reconnect or visual QA. Test matching builds in-game
before deployment.
