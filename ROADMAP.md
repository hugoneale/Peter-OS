# Roadmap

Small releases, each usable on its own.

| Release | What it adds |
| --- | --- |
| 0.2 (done) | Background, new menu, setup, realistic voice, talking, AI services, PIN, encrypted money records |
| 0.3 (done) | SafeSerf as a real browser, saved passwords, the AI reading web pages, a sign-in window for AI services, the new Home page |
| 0.4 (done) | SafeSerf drawn by Companion itself, one cookie notice, Claude, ChatGPT and Gemini, connected devices, photo albums, automatic backups to a drive |
| 0.4.1 (done) | Typing and pressing Enter in a new SafeSerf tab |
| 0.5 (done) | Email inside Companion for BT, Gmail, Outlook, Yahoo and others, with several accounts to switch between. Automatic locking. The print window. Our own document viewer |
| 0.6 (done) | My Money as a full budget program, with the bank's own website beside it. "Is this a scam?" |
| 0.6.1 (done) | Faster email that checks by itself and opens emails it has already fetched at once |
| 0.6.2 (done) | Every screen laid out again. Blocks across the width instead of long rows, less scrolling, one pop-up at a time that remembers where you were, your own size and spacing, and no gaps or squashed parts at any window size. The AI connections screen is the pattern: a grid of companies, each showing in words and a sign whether it is connected and chosen |
| 0.6.3 (done) | One shared layer under every screen for layout, reading aloud, screen readers and other needs, including web pages. AI connections by MCP, always behind the same question. Context managers: passive for what is on the screen, active for what the AI looks up |
| 0.6.4 (done) | Typing help that works everywhere, from the address bar to letters. Pressing any text box opens it in full, in very large type, on top of everything, with big Enter and Close buttons. Suggested words, a list of suggestions under every search, and Tab to accept one. One dictionary for the whole app |
| 0.7 (done) | Weather from the Met Office and a weather journal that can be printed. News from four outlets. Both shown on Home |
| 0.7.1 (done) | Calendar and reminders, typed in ordinary words, with what is coming up shown on Home. Simple photo editor |
| 0.8 (done) | Letters, spreadsheets and slides, on LibreOffice's engine behind our own simple screens |
| 0.9 (done) | Trusted helper, video calls, and simple controls for Wi-Fi and volume |
| 0.10 (done) | Add-on store with the first four guides. Payment is not connected |
| 0.11 (done) | Pictures again: numbered pages, sections, folders, drag and drop |
| 0.12 (done) | Smart search, and Home that turns into a conversation |
| 0.13 (done) | Our own music and video player, made for older and disabled people. Very large controls, subtitles, clearer speech, and carrying on from where it was left |
| 0.14 (done) | Games: sudoku, crosswords, word searches and more, made in a moment at the difficulty wanted, played on the screen or printed in large type |
| 0.15 (done) | A new layout on every screen, starting on a light look. Companion has a face, a page of its own, and a panel beside every screen. |
| 0.15.1 (done) | My Money, Email and My Files laid out again to match. The AI companies' logos taken out, because they need each company's permission |
| 0.15.2 (done) | A full regression test of the whole app with a real mouse and keyboard, and the faults it found put right. What it covered, and what still needs a real computer, is in `docs/regression-test.md` |
| 0.16 (done) | A weather forecast that is free and needs no key or account. A Met Office key is a choice, and one that does not work no longer means no forecast. SafeSerf tells websites its true window size, and helps when a check for robots keeps coming back |
| 0.17 (done) | A map for planning drives, walks and journeys by bus or train, with notes and printing. Contacts. Shopping, with the user's own details filled in after a yes. Favourites for emails, pictures and documents. Search that works without an AI. The Paper look, in the style of the 1940s, offered once to people already here. The same budget amounts everywhere. Web pages scroll evenly and rest when nobody sees them. SafeSerf is called Internet on the screen |
| Next, after Release 1 | Help for whatever is hard: a choice at the start, a simpler Home, Help now, talking with somebody beside you, where things were put, everyday jobs, one button for everything, a keyboard on the screen, and more short lessons |
| Next | Companion's own editors for letters, spreadsheets and slides, with nothing else to install. Made to be used with the keyboard alone, and to say what they do |
| Next | The full picture editor, simple at first with the rest behind "More tools", and a viewer that fills the screen. Built in, the same on Linux and Windows |

## Last of all: the full regression test

Until then each release checks only what it changes. When everything above is
finished, every function in the whole app is used the way a person would use it,
with a real mouse and keyboard, and must do what that person would expect:

- **Every screen and every button**, from a first start to turning off, at small
  and large screen sizes, at every writing size, and with the keyboard alone.
- **SafeSerf**: new tabs, typing, Enter, back and forward, scrolling, lists,
  sending and saving files, pop-up pages, cookies, passwords and printing.
- **Things going wrong**: no internet, a full disk, a drive pulled out, a wrong
  password, a damaged file, and the program closing unexpectedly.
- **Everything typed is kept**, and nothing is sent, deleted or paid for unless
  the user has said so.
- A report of what was tested, what was only simulated, and what has to be tried
  on a real computer with real accounts.

## Typing help (0.6.4)

- **The large typing box** shows everything in the box at once, so nobody needs
  the arrow keys to read a long address. Enter does what Enter does in that box.
  Close, or Escape, goes back and keeps what was typed.
- **Suggestions** come from words used before, the dictionary, contacts, files,
  favourites and past searches. They stay on this computer.
- **Tab** accepts a suggestion only while one is showing. Otherwise it moves to
  the next box, as people who use the keyboard or a screen reader expect.
- **The dictionary** marks words it does not know, offers spellings, and has "Add
  to dictionary". The list is changed in Settings and is used by every box.
- **Never in private boxes.** Passwords, PINs, keys and anything on a bank's page
  are not suggested, checked or remembered.
- **Live suggestions from the search company** send each letter as it is typed, so
  they are a choice in Settings that starts switched off.

## A rule for the whole app

Everyday things open inside Companion. Files, PDFs, pictures, films, music,
documents, email and web pages never send anybody to another program, because a
strange window is the easiest way to get lost. Where something can't be opened
here, Companion says so plainly instead of opening another program unasked.

## 0.7 Weather and a weather journal

- **The forecast.** Today and the days ahead from the Met Office, for a place the
  user chooses: temperature, chance and amount of rain, wind, humidity, and when
  the sun rises and sets. Each day has a picture, a word and the numbers, so
  colour is never the only sign. It can be read aloud.
- **My weather journal.** The user writes down their own readings for any day:
  temperature, rainfall, daylight hours, humidity and wind speed, with a note if
  they like.
- **Two daylight columns.** Recorded daylight hours are what the user saw. Real
  daylight hours are from sunrise to sunset, worked out from the date and place.
- **A table by date.** Pick a month or any two dates to see the readings in a
  table, with the highest, lowest, average and total rain.
- **Printing** the table goes to Companion's own print window, in large print too.
- **Without the internet** the journal still works. The forecast shows when it was
  last brought up to date.
- **No key since 0.16.** The forecast comes from MET Norway, which is free and allows
  programs that are sold. Before 0.16 it needed a Met Office key, and that is still a
  choice. The rest of this point is about that key.
- **A free key of their own.** Each person uses their own free Met Office key, which
  allows 360 requests a day, far more than one person needs. Companion opens the
  page, shows each step, and has a Paste button, as it does for the AI.

## 0.7 News

Before Companion is ever sold, each outlet has to be asked: their lists are for
personal use only.

- Headlines from BBC News and other outlets, chosen by the user, with a short
  summary, the time and the name of the outlet. The full story opens in SafeSerf.
- Larger writing, read aloud, and no adverts or pop-ups in the list.
- Each outlet's rules for using its headlines are checked before it is included,
  and again before Companion is sold.

## 0.5 and 0.7.1 Notifications and upcoming

The panel is on Home from 0.3 and shows things about the computer. Email adds new
messages from people the user knows. The calendar adds appointments, birthdays and
medicine reminders for today and tomorrow. At most three show at once, the most
pressing first, and pressing one opens it. With a PIN chosen, Home shows how many
messages there are but not who sent them.

## 0.11 Pictures

- **Numbered pages** along the bottom, with Back and Next, instead of one long page.
- **Sections** by the folder the pictures are from, each with its name and place at
  the top, and by year.
- **Drag and drop** pictures onto a folder to move them, with Undo. Ticking and
  "Move to" does the same for anybody who can't drag.
- **New folder** wherever pictures are shown.

## 0.12 Smart search and Home

**The index.** Documents, letters and pictures are turned into numbers that stand
for what they mean, so the right one can be found from an ordinary question. This
happens on the computer, and the index is kept encrypted with the other records.
The AI never gets the index. It gets the few passages that answer the question,
after a yes.

- *"I want to see a photo of my grandson."* A person has to be named once, on one
  picture. After that Companion shows the ones it thinks are the same person, and
  each can be corrected.
- *"Can I see photos from 2015?"* Uses the date inside the picture.
- *"What was the price on my latest energy bill?"* The answer is on the left and the
  bill on the right, with the place highlighted.
- *"Can you organise photos of my children?"* Shows the folders it would make and
  what would go in each. Nothing moves until the user agrees, and it can be undone.

**Home** stays as it is until something is typed. Then it becomes a conversation
on the left, with the photograph, document or page it is about on the right. Back
to Home is always one press.

**Email and money** may be looked in from Home to answer a question, but only
after the user has said yes, and it asks every single time. They are never part
of the saved search index, and are locked again afterwards.

## 0.10 Add-on store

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

## Watch

Television, films and videos from every service somebody has, found from one box. See
the README for what it does and what the services do not allow. Still to do:

- Try it with real accounts for each service, on Fedora and on Windows 11.
- Open the exact episode on more services, if they give each one an address that lasts.
- Ask The Movie Database for a commercial licence before Companion is sold.

## Before anybody else relies on it

Test with older people and with a screen reader, on real Fedora computers. Have
the PIN, passwords, SafeSerf and email reviewed by somebody independent. Run it on
Windows, where SafeSerf still needs its own page engine.
