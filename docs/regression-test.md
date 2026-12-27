# The full regression test, 0.17.0 to 0.17.3

Done on 25 December 2026. Linux was tested in an Ubuntu container with a
pretend screen, and Windows in Wine, a stand-in for Windows. Neither was a real
Fedora or Windows computer. The 12 fixes under Linux are in 0.17.2.

## Linux

### Passed

- 267 automatic tests, on 0.17.1 with the fixes. One failed first, because it
  expected a daily reminder to begin today at any hour. It was changed to match the
  new behaviour and passes.
- 286 automatic tests, on the code of the first full Windows build.
- With a mouse and keyboard: first start, all 11 menu pages, all 10 parts of
  Settings, letters, spelling, documents, spreadsheets, slides, pictures, music,
  films, games, calendar, reminders, contacts, money, the PIN, favourites and
  searching from Home.
- The family tree makes itself from Contacts, asks where a grandchild belongs, and
  prints on one page.
- The browser: new tab, typing at once, Enter, address box, lists and questions on
  pages, back and forward, downloads, passwords, sign-in and printing a page.
- Things going wrong: closed by force, damaged files, a full disk, no internet.
- The menu and the browser from the keyboard alone.
- Against something pretend: email, a bank's page beside the budget, a printer.
- Screens at the smallest window, and with writing at twice the size. A dozen
  of the newest were looked at, and the rest were checked by program.

### Found and put right

1. On a slow computer, letters typed before the large typing box opened were lost
   or mixed up.
2. Print on a website opened a different, small print window. It uses ours now.
3. A question asked by a website did not take typing or Enter.
4. Escape did not close the print window.
5. Ctrl+T, Ctrl+W, Ctrl+R, F5 and Alt with the arrows did nothing.
6. The scroll bars on websites were dark blue.
7. A screen reader could not name the button that chooses a file on a website.
8. "Dentist on Tuesday at 2:30" typed on Home searched the internet. It offers to
   go in the calendar now.
9. Wide pictures were shown on upright paper before printing.
10. "What was my electricity bill" did not give the amount.
11. A daily reminder made after its time said it would begin today.
12. When something could not be printed, the picture of the paper still said
    "Getting it ready". This one builds, but was not looked at on the screen.

### Found and left

- A screen reader can still reach what is behind a pop-up.
- The Privacy page shows its title twice.

## Windows

The first build with every Windows part in it (commit d2d3456, after 0.17.3) was
tried in Wine later the same day. It has not run on a real Windows computer.

### Passed, in Wine

- On 0.17.1: setting up, all 11 menu pages, letters with spelling and saving, choosing a PIN,
  a wrong PIN, contacts, the family tree from Contacts, calendar, Home search,
  sudoku, pictures, My Files, and starting again after being closed by force.
- Turn off as far as its question, and going back to normal Windows.
- On the full build: all 11 menu pages again, and what 0.17.1 saved is kept.
- PDFs open, search, and unlock with a password. The paper is shown before printing.
- Songs play, pause, go on to the next and stop at the end. A film without sound
  plays, pauses and stops at the end.
- The realistic voice reads a page aloud, and speech is understood. Its files were
  put in place by hand and matched their fingerprints, so the download inside
  Companion was not tried.

### Found and put right

1. PDFs that an earlier Windows version had looked at were never found by the words
   in them. They are read once more now.
2. A wrong password for a PDF was not explained, and the message stayed after it
   opened. This was on Linux too.

### Found and passed on

- With no speakers or headphones, the clock of a song runs past its end and does
  not stop when paused. It may be Wine.
- Without Office, the message names only Microsoft Excel, although LibreOffice
  would do.

### Could not be tested in Wine

- Websites, films with sound, and office documents inside Companion.
- Wi-Fi, brightness, Bluetooth, real printers and starting with the computer.
- Email, weather, news and maps with the internet.

## Not tested on either, because it needs the real thing

- Real email accounts, live AI, the live forecast, news, shops, routes and maps.
- Real speakers, microphones, cameras, printers, USB sticks and Wi-Fi.
- Installing on a real Fedora or Windows computer.
- Three tests of sound, video call windows and a pretend network, and the talk with
  a stand-in AI, were not run again this time.
