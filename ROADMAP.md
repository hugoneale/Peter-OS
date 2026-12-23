# Roadmap

Small releases, each usable on its own.

| Release | What it adds |
| --- | --- |
| 0.2 | Background, orb, new menu, setup, realistic voice, talking, AI services, PIN, encrypted money records |
| 0.3 | SafeSerf as a real browser: tabs, favourites grid, password manager. The AI may read the page as text, or see a picture if allowed. It never sees passwords |
| 0.4 | "Is this a scam?" for messages, emails and websites. Automatic backups |
| 0.5 | Email for BT, Yahoo, Gmail and others. Contents encrypted; the AI gets a summary only after a yes |
| 0.6 | PDF viewer, simple photo editor, calendar and reminders |
| 0.7 | Letters, spreadsheets and slides, on LibreOffice's engine behind our own simple screens, working with email |
| 0.8 | Trusted helper, video calls, and simple controls for Wi-Fi, volume and printer |

## Later: add-on store

Optional paid add-ons, installed from a store inside Companion. The same kind of
content can still be reached free through SafeSerf.

- **Plant guide**: a wiki of plants, with help managing them through the seasons.
- **Cooking guides**: a large cook book people can add to, with easy printed pages
  for different levels of sight.
- **Technology guide**: understanding and managing the modern world.
- **Entertainment hub**: brings streaming services together.

What this asks of the code now: each place in the menu is one `Page` with its own
file in `crates/shell/src/pages`, and the AI reads only parts listed in
`context.rs`. An add-on should bring a page and its parts, and get nothing else.

## Before anybody else relies on it

Test with older people and with a screen reader, on real Fedora computers. Have
the PIN, passwords and email reviewed by somebody independent. Run it on Windows.
