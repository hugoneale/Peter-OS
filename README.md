# Companion Desktop

A calm, full-screen desktop for people who find computers difficult. It opens
when the computer starts, and the normal desktop is always one button away.

Fedora comes first. Windows 11 is built from the same code.

## Install on Fedora

    sudo dnf install ./companion-desktop-0.4.0-1.x86_64.rpm

Then open **Companion Desktop** from the app list. The first screen asks your
name, then takes you through reading, colours, voice, AI, a PIN and starting up.

LibreOffice opens documents and spreadsheets, if it is installed:

    sudo dnf install libreoffice-writer libreoffice-calc libreoffice-impress

To remove it: `companion-desktop --uninstall`, then `sudo dnf remove companion-desktop`.
Letters and money records are kept.

## SafeSerf

A web browser inside Companion, on the engine GNOME Web uses (WebKitGTK), which
Fedora keeps up to date. It runs as a separate program, so a bad page cannot take
the desktop down with it.

- Always asks for the protected version of a site. A link to one without it opens
  only after a warning. A site with a faulty certificate cannot be opened.
- Stops at addresses that imitate well-known names, and warns about pages that
  claim the computer is infected. It will not catch everything.
- Saves documents and pictures only. Programs are refused.
- **Save** puts a page in the favourites grid. The cross on a tile removes it.
- Passwords are offered to be kept after signing in, encrypted, and filled in only
  on the same website and only when asked. The AI never sees them.
- **Ask** lets the AI read the words on the page. Banks, email, and sites that have
  been signed in to need a yes first. Pictures of pages are off until turned on in
  Settings, and need a yes each time.
- If it fails three times in five minutes, pages open in the normal browser.

## Connected devices, albums and backups

- Anything plugged in appears at the top of **My Files**. **Connected devices**
  lists everything, with Safe to remove and help if something is not working.
- **Pictures, Albums** shows every folder inside Pictures. Moving photographs can
  be undone, and removing an album keeps its photographs.
- **Settings, Backups** copies Documents, Pictures and the locked records to a
  drive you choose, once a day while it is plugged in. Older copies are kept in
  `Companion Backup/Older copies` on the drive. The files there are ordinary
  files, so they can be opened on any computer.
- Phones and cameras need `gvfs-mtp`, `gvfs-gphoto2` and, for iPhones,
  `gvfs-afc`. Fedora Workstation has these already.

## The realistic voice and talking

Press **Talk**, or Settings, **Voice and talking**. The voice and hearing files are
downloaded once (461 MB, from the sherpa-onnx project on GitHub) and checked
against fixed fingerprints. After that, speech works without the internet and
sound never leaves the computer. A talk ends with the button, by saying "goodbye",
or after three quiet minutes. It does not listen while it is speaking.

To try sound on its own:
`cargo run --release -p companion_voice --example check -- ~/voice-test`

Voices: Kokoro (Apache 2.0). Hearing: Moonshine and Silero (MIT).

## AI

Settings, **AI assistant**. "Get a key from Groq" opens Groq in a window inside
Companion; sign in, make a key, press its Copy button, then **Use this key**.
OpenRouter has a sign-in button. Ollama runs on this computer. "Add another service" takes
any address that works like OpenAI's. AI is off until somebody chooses it.

- Short, familiar requests never reach the AI. They are free and stay here.
- The AI is told the name of the open screen and a list of parts it may ask for.
  Letters, file names, private web pages and money totals are sent only after a yes, each time.
- It can use only the actions in `crates/ai/src/tools.rs`. None of them can run a
  command, send anything or move money.
- Conversations are kept in memory only. Keys go in the GNOME keyring, or in a
  file only this user can read if the keyring is missing or locked.

## The PIN

Money records and saved passwords are always encrypted, and loaded only while they
are being used. With
a PIN they also need the PIN, or the recovery code shown when it was chosen.
Without one, the computer's own sign-in is the only protection. A short PIN stops
other people using this computer. It would not stop an expert who had copied the
files and had time to try every number.

## Build on Fedora

    sudo dnf install cargo rust gcc gcc-c++ alsa-lib-devel gtk3-devel webkit2gtk4.1-devel rpm-build
    cargo build -p companion_browser           # SafeSerf
    cargo run -p companion_shell -- --window   # in a window, for testing
    ./packaging/build-rpm.sh                   # makes dist/*.rpm

Needs Rust 1.95 or newer (`rustc --version`). Use rustup if Fedora's is older.

    cargo test --workspace                     # the checks
    SCREENS=screens cargo test -p companion_shell -- --ignored   # a picture of every screen

## If something goes wrong

- Alt+F4 asks to go back to the normal desktop. The Super key still shows GNOME.
- `companion-desktop --stop-starting` stops it opening by itself.
- If it fails four times in two minutes it closes and stops starting by itself.
- Notes about faults are in `~/.local/share/companion-desktop/problems.txt`.

## How it is arranged

| Folder | What it does |
| --- | --- |
| `crates/core` | Requests, money records, file search, letters, settings, saving, fault rules. No screen or system calls. |
| `crates/platform` | The only code that talks to Fedora or Windows. Each function does one named thing; there is no general "run a command". |
| `crates/voice` | The realistic voice, hearing, and their download. Linux only so far. |
| `crates/ai` | AI services, keys, sign-in, and the complete list of actions an AI may ask for. |
| `crates/browser` | SafeSerf's page engine, a separate program. Linux only so far. |
| `crates/shell` | The screens and the controls. |
| `packaging` | The Fedora package. |

The program runs as two processes. One only watches, and makes sure the user
ends at a working desktop if the other, which draws the screen, closes or fails.

On GNOME the screen uses XWayland, because Wayland does not let an app keep the
floating Home button on top.

## Not built yet

See `ROADMAP.md`. For now Email opens the email company's own web page.

## Windows 11

    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

It compiles without SafeSerf's own engine, so web pages open in the usual browser.
It has not yet been run on a Windows computer.
