# Sending updates to somebody's computer

You change the code at home and press one button. A Windows computer that has
Companion installed takes the new version by itself when it is next on and online.

## Send one

1. Put your changes on `main`.
2. On GitHub: **Actions**, **Send an update**, **Run workflow**. Type the new version,
   such as `0.18.0`, and what is new in a few plain words. Companion says those words.
3. GitHub builds it, tests it on real Windows, and tries it as an update there. If
   anything fails, nothing is sent.
4. Open **Releases**. The new version waits there as a draft. Download it and try it
   yourself if you like. Then press the pencil and **Publish release**.

Tick **Send it as soon as every check has passed** in step 2 to leave out step 4.

**In a hurry** skips most tests, which saves about 15 minutes. The program is still built,
opened once and signed, and each computer still tries it before keeping it.

The name on GitHub can be anything, such as Release 0.5. The version is what computers
compare, so it must always go up: Release 0.5 is 0.18.0, and Release 1 is 1.0.0.

Nothing reaches anybody before it is published. A program put in Releases by hand is
ignored, because it is not signed.

## Before you publish

A draft reaches nobody, so updates can wait there for as long as you like. When a draft is
made, **Rehearse the real update** starts by itself. The version people have now takes the
real files of the draft on Windows computers that are thrown away, and everything that was
saved is compared. It also makes the update go wrong, and sees that the version before comes
back. Publish only once it is green. It can be run again under **Actions**, and the pictures
it took are at the bottom of its page. Sending an update at once leaves it out.

## What the user has kept

No update goes out unless it can open the favourites, contacts, family tree, calendar,
budget, details and settings that every earlier version saved, and finds them unchanged.
This is never skipped. The records are in `crates/core/tests/saved`, about people who
don't exist. When a new version keeps something new, the test says how to add to them.

## On the other computer

- Companion looks a minute after it opens, and then every half an hour.
- The new version is put in when the computer next starts. If the computer stays on, it
  is put in once nobody has touched it for 20 minutes and nothing is open.
- On the telephone, to have it at once: **Settings**, **New versions**, **Look for a new
  version**, then **Change to it now**. The first line there says which version it is.
- If Companion has been closed with **Normal Windows**, it looks when it is next opened.

## When something goes wrong

- **The new version does not open, stops, or can't read the saved records.** The old one
  is still installed and still in charge. It closes the new one, puts the records back as
  they were, and says so. That version is not tried again. The next one is.
- **It opens, and later keeps closing by itself.** After four times in two minutes the
  version before is put back. Everything written since stays.
- **It opens, but something in it does not work.** No program can notice that by itself.
  Use **Go back to version …** in Settings, New versions, or send a higher version that
  mends it.
- **Something is reading Companion's file, such as a virus checker.** The new version is
  used from where it was fetched, and put in place at the next start. If both files were
  held at the worst moment, so that nothing is left where Companion is installed, the new
  version puts the one before back within a minute. Only a power cut in the instant between
  the two needs a person: open a download of Companion, and it installs itself again.
- **You published one that is wrong.** Delete it in Releases, and computers that have not
  taken it yet will not. Those that have need a higher version. A lower one is never taken.
- **Nothing opens at all.** The normal desktop shows, and Companion goes on looking every
  ten minutes until the computer is switched off, so a version that mends it can still
  arrive.

Settings, New versions shows which version failed, when and why. The report in Help has
more. The last few copies of the records from before each change are in
`%LOCALAPPDATA%\CompanionDesktop\update\records`.

**If you change how records are saved** so that the version before could not read them,
add one to `RECORDS` in `crates/update/src/lib.rs`. Going back is then not offered later,
as it would lose what was written since.

## The key

Every new version is signed. Companion has the public half of the key, in
`crates/update/key.txt`, and takes nothing that the secret half did not sign.

The secret half is in two places: a file on Hugo's own computer, and GitHub, as
`COMPANION_UPDATE_SECRET` in an environment called `release` that only `main` may use. It
must never be in the code, a chat or an email.

- Whoever has the secret half and can publish here can put a program on every computer
  with Companion. Keep two-step sign-in on for the GitHub account.
- If it is lost, no computer can be updated again except by hand. Keep a copy on a USB stick.
- To change it, add a line to `key.txt` with the new public half, send that version signed
  with the old key, and use the new key from then on.

## Before the first computer

- **Companion-Setup** in the download puts it on the computer. See [setup.md](setup.md).
  CompanionDesktop opened by its own name still installs itself the first time it is
  opened after its first questions are answered. Until then it can't take new versions.
- **Over an early copy, without this in it:** open Companion-Setup and it asks for the old
  one to be closed. It uses the same settings and records, and replaces the old copy.
  If it was opened from the Desktop, delete that old file so that it isn't opened by mistake.
- Look in Windows Security, App and browser control, **Smart App Control**. When it is on,
  Windows blocks programs that it does not know and that have no certificate, and each new
  version of Companion is one. Buying a certificate, or turning that off, is the way round it.
  If it blocks an update, the old version stays.
- The version installed first must have this in it. One without it has to be replaced by hand.

## Testing it

`scripts/try-updates.py` installs an old version on a computer that is thrown away, and
sends it a version that stops, a file that is not a program, one that works, and then
faults. `scripts/try-setup.py` goes through Setup by the names of its buttons. GitHub
runs both for every pull request.
