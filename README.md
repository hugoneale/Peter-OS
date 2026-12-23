# Companion Desktop

A calm, full-screen desktop for people who find computers difficult. It opens
when the computer starts, and the normal desktop is always one button away.

Fedora comes first. Windows 11 is built from the same code.

## Install on Fedora

    sudo dnf install ./companion-desktop-0.1.0-1.x86_64.rpm

Then open **Companion Desktop** from the app list. The first screen asks how it
should look, and whether to start with the computer.

LibreOffice opens documents and spreadsheets, if it is installed:

    sudo dnf install libreoffice-writer libreoffice-calc libreoffice-impress

To remove it: `companion-desktop --uninstall`, then `sudo dnf remove companion-desktop`.
Letters and money records are kept.

## Build on Fedora

    sudo dnf install cargo rust gcc rpm-build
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
| `crates/shell` | The screens, the sphere and the controls. |
| `packaging` | The Fedora package. |

The program runs as two processes. One only watches, and makes sure the user
ends at a working desktop if the other, which draws the screen, closes or fails.

On GNOME the screen uses XWayland, because Wayland does not let an app keep the
floating Home button on top.

## Not built yet

- Speaking to it on Fedora. It can speak; it cannot listen.
- AI. Requests are understood by a fixed set of rules in `core/src/intent.rs`.
- SafeSerf. That button opens the normal web browser, with no added protection.
- Full accounting. My Money is a simple record of money in and out, not encrypted.
- Starting *instead of* GNOME. It opens over GNOME.

## Windows 11

    rustup target add x86_64-pc-windows-gnu
    cargo build --release --target x86_64-pc-windows-gnu

It compiles, but has not yet been run on a Windows computer.
