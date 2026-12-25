# Signing in on Google's and Microsoft's own pages

Both companies only show their sign-in page to programs they know. Registering
costs nothing, but Microsoft now asks for a bank card to prove who you are. It gives Companion a name (a "client ID"), not a password to anybody's email.

Gmail also works without this, with an app password. Outlook and Hotmail do not.

## Microsoft, for Outlook, Hotmail and Live

Microsoft no longer registers programs for a personal account by itself. It needs a
"directory", which comes with a free Azure account. Making one asks for a phone
number and a credit or debit card. Microsoft says that nothing is charged unless you
move to a paid plan, though a hold of about one pound may show for a while. Do this
once, for everybody who uses Companion. Nobody else needs an Azure account.

1. Make a free account at <https://azure.microsoft.com/pricing/free-trial/>. If you
   have one already, go straight on. Then sign in at <https://entra.microsoft.com>.
2. Open **App registrations**, then **New registration**.
3. Name: **Companion Desktop**.
4. Accounts: **any organizational directory and personal Microsoft accounts**.
5. Redirect address: choose **Public client/native (mobile & desktop)** and type
   `http://localhost`. Press **Register**.
6. Copy the **Application (client) ID**.

## Google, for Gmail

1. Go to <https://console.cloud.google.com>, make a project called Companion, and
   turn on the **Gmail API** for it.
2. Open **Google Auth Platform**. Fill in the name and your email address, and
   choose **External**.
3. Under **Audience**, leave it on **Testing** and add your own Gmail address as a
   test user.
4. Under **Data access**, add the permission `https://mail.google.com/`.
5. Under **Clients**, press **Create client**, choose **Desktop app**, and copy the
   client ID and the client secret.

While it is on Testing, only the test users can sign in, and Google asks them to
sign in again every seven days. Before other people can use it, Google has to check
the program, which it says can take several weeks. An app password avoids both.

## Telling Companion

Put them in one file. Leave out any you do not have.

    sudo mkdir -p /etc/companion-desktop
    sudo nano /etc/companion-desktop/email-sign-in.json

    {
      "microsoft_id": "...",
      "google_id": "...",
      "google_secret": "..."
    }

On Windows the file is `C:\ProgramData\Companion Desktop\email-sign-in.json`. When
building a package to give to other people, the same three can be built in with
`COMPANION_MICROSOFT_ID`, `COMPANION_GOOGLE_ID` and `COMPANION_GOOGLE_SECRET`.
