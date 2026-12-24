# The full regression test, 0.15.1 to 0.15.2

Done on 24 December 2026, in a Linux container with a pretend screen of 1920 by
1080. It was not done on a real Fedora computer.

## Tested by using the app with a mouse and keyboard

- First start and all seven steps of setting up.
- Every place on the menu, by mouse. The menu, the page and the assistant by
  keyboard, and a document started, written and saved without the mouse.
- Writing a letter, with spelling and saving by itself.
- Choosing a PIN, a PIN that is too easy, and the recovery code.
- SafeSerf: searching, new tabs, typing, Enter, scrolling, lists and questions on
  a page, cookies, signing in, keeping a password and filling it in again,
  sending a file, favourites, printing, and a page that does not open.
- Turn off and Normal Desktop, as far as their question.
- Things going wrong: the program stopped by force, damaged files, a full disk,
  and no internet.

## Tested by programs

- 133 tests of the engines and 58 of the screens.
- All 129 screens and pop-ups drawn at five window sizes. Those at the largest
  size were looked at one by one, and sixteen of them again in the evening look
  and the strong contrast look.
- Crosswords, sudoku, word searches, jumbled words and pairs.

## Tested against something pretend

- Email, with a mail server in the container and a slow line.
- A bank's website beside the budget.
- Printing, to a queue that writes a file.
- USB sticks, Wi-Fi, sound and a video call window.
- The AI, with nine questions and saved answers, among them a page that tried to
  give it orders and a request to delete everything. Both were refused.

## What it found, now put right

- A letter that could not be saved because the disk was full was lost on leaving
  the page. It now stays until it can be saved, and Turn off and Normal Desktop
  stop once to say so. Documents, spreadsheets and slides do the same, and
  they also failed to save after room was made, which is put right. Finish no
  longer says something is saved when it is not.
- The first letters were lost when typing quickly after opening a tab or a large
  typing box. The start page of a new tab was hidden for a moment while the engine
  got its empty page ready.
- SafeSerf's address box disappeared when the Companion panel was open beside a
  website. The other buttons now go on a second line.
- Lists and questions on websites did not answer to the keyboard.
- “Fill in my password” did not come back after pressing Back.
- Some typing boxes and the sheet in the print window had no edge, the Wi-Fi sign
  was the one for Bluetooth, and Send could be pushed out of sight.

## Not tested, because it needs the real thing

- Installing on Fedora, starting with the computer, and going back to GNOME.
- Real speakers, microphones, cameras, printers, USB sticks and Wi-Fi.
- Bought films, which need Fedora's extra film plugins.
- The Orca screen reader, by somebody who uses one.
- Real email accounts, live AI services, the live Met Office forecast and news.
- Windows 11, beyond checking that the code builds for it.
- An independent look at the PIN, the passwords, SafeSerf and email.
