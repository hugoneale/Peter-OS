# Setup on Windows

Companion-Setup.exe is the same file as CompanionDesktop.exe. When its name begins with
Companion-Setup, or it is started with `--setup`, it opens as Setup. So there is one
program to build, to sign and to update. `crates/shell/src/installer.rs` is all of it.

It puts the program where it has always gone, `%LOCALAPPDATA%\Programs\Companion Desktop`,
for the person who is signed in. That needs no administrator, and it is what lets
new versions come by themselves. Records stay in `%LOCALAPPDATA%\CompanionDesktop`.

## What it asks

1. Who it is for. Somebody who is helping gets their own wording, and one more choice.
2. Nothing: it looks at the account, Windows, the room on the disk, and whether Companion
   is open. It stops when it was opened with another person's administrator password,
   because Companion would then go to that person.
3. What is hard for them, the same list as in Companion, and more than one can be chosen.
   This changes Setup at once, and Companion starts out that way.
4. How Companion opens: with the computer, only by hand, or, for a helper to choose,
   instead of Windows.
5. Install. Nothing on the computer has changed before this.

When Companion is here already, it offers to open it, to mend or change it, or to take it
off. Mending and changing leave every choice alone. An older Setup never replaces a newer
Companion.

It reads each page aloud unless a screen reader is on. **F8** reads the page again.
It follows Windows' own strong contrast.

## Without a window

    Companion-Setup.exe --quiet [--with-computer]
    CompanionDesktop.exe --uninstall --quiet

These close Companion if it is open. The answer is 0 when it worked.

## The warning about an unknown publisher

Windows warns about each new version until enough people have opened it, or stops it
altogether where Smart App Control is on. A certificate from a recognised company gives it a name
and gets it past Smart App Control. It does not take away the first warning at once.
If there is one, the program has to be signed with it before `companion-sign` signs the
update, as that signs the finished file.
