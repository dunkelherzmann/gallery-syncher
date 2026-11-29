# Your own Google sign-in for Gallery Syncher

Gallery Syncher sends photos to Google Photos and Google Drive and reads Takeout archives from Google Drive. Google lets an app do
that only through an **OAuth client**: a small record in a Google Cloud project that says "this app may ask you
for these permissions". The app ships no client of its own (SPECIFICATION 3.5), so each person makes one, once.
It is free and needs no billing account. It takes about ten minutes.

The result is a JSON file (`client_secret_….json`) that you import into the app:

```sh
gallery-syncher google-client ~/Downloads/client_secret_….json
```

The app keeps the client in its saved sign-ins (the vault behind your Administrator Password); you can delete the
file afterwards.

**The file is the app's ID, not your account.** It doesn't sign anyone in by itself: each person still signs in with
their own Google account in the browser. A client in "Testing" only lets in the accounts listed as its test users,
so the simplest rule is one client per person, each made with this guide.

`scripts/google-cloud-setup.sh` (Mac, Linux) and `scripts/google-cloud-setup.ps1` (Windows) walk through the
same steps: they open each page in your browser, wait for you, and import the file at the end. Google offers no
way to create the consent screen or a Desktop client from a script, so those steps stay in the browser.

## Before you start

- A Google account (the one whose Google Photos and Drive you'll use).
- **2-Step Verification** on that account: since March 2026 the Cloud console refuses accounts without it
  (myaccount.google.com → Security → 2-Step Verification). If you turn it on now, keep the backup codes in your
  password manager, not in Downloads.
- Use a browser where you can sign in to Google (with your passkey or password).

## 1. Create a project

1. Open https://console.cloud.google.com/projectcreate (accept Google Cloud's terms if asked the first time).
2. **Project name:** `Gallery Syncher`. Leave the location as "No organization". Click **Create**.
3. Wait for the notification, then make sure the project picker at the top shows *Gallery Syncher*.

You don't need the free trial or billing: dismiss the "Start free" banner.

## 2. Turn on the two APIs

1. https://console.cloud.google.com/apis/library/photoslibrary.googleapis.com → **Enable**.
2. https://console.cloud.google.com/apis/library/drive.googleapis.com → **Enable**.

(Add `?project=<your project ID>` to the address if the picker shows another project.)

## 3. The consent screen

1. https://console.cloud.google.com/auth/overview/create
2. **App name:** `Gallery Syncher`; **User support email:** your own address.
3. **Audience:** **External**. (Internal is only for Google Workspace organizations.)
4. **Contact information:** your own address.
5. Tick **I agree to the Google API Services: User Data Policy**, then **Continue** and **Create**.

## 4. The permissions (scopes)

1. https://console.cloud.google.com/auth/scopes → **Add or remove scopes**.
2. Under **Manually add scopes**, paste these four (one line, separated by commas), then **Add to table**:

   ```
   https://www.googleapis.com/auth/photoslibrary.appendonly,https://www.googleapis.com/auth/photoslibrary.readonly.appcreateddata,https://www.googleapis.com/auth/drive.readonly,https://www.googleapis.com/auth/drive.file
   ```

   | Scope | What it lets the app do |
   |---|---|
   | `photoslibrary.appendonly` | Add photos and videos to your Google Photos, and make albums |
   | `photoslibrary.readonly.appcreateddata` | See only what the app itself added (to skip what it already sent) |
   | `drive.readonly` | Read your Takeout archives from Google Drive |
   | `drive.file` | Save files in its own Syncher folder in Google Drive, and change only what it made |

3. Make sure all four are ticked, click **Update**, then **Save**.

## 5. Add yourself as a test user

1. https://console.cloud.google.com/auth/audience → **Test users** → **Add users**.
2. Type your own Google address, press Return, click **Save**. The page should show "1 user (1 test …)".

## 6. Create the Desktop client and download it

1. https://console.cloud.google.com/auth/clients/create
2. **Application type:** **Desktop app**. (Not "Web application": the app signs in through a loopback address,
   which only Desktop clients allow.) **Name:** `Gallery Syncher`. Click **Create**.
3. In the "OAuth client created" box, click **Download JSON**. Close the box.

If you miss the button: open the client from https://console.cloud.google.com/auth/clients, and under
**Client secrets** use the download icon.

## 7. Import it

```sh
gallery-syncher google-client ~/Downloads/client_secret_….json
```

It asks for the Administrator Password (or reads `GALLERY_SYNCHER_PASSWORD`), checks the file is a Desktop client,
and prints the project and client ID (never the secret). `gallery-syncher google-client` with no file shows what is
imported. Importing a different client forgets the old Google sign-in, since its token only works with the client
that made it.

## Testing or production

A new consent screen is in **Testing**. That works, with one catch: Google ends a test app's sign-in after
**7 days**, so you'd sign in again each week. To avoid that, on https://console.cloud.google.com/auth/audience click
**Publish app** (it may first ask you to finish the Branding page). Without Google's verification, a published app
is fine for personal use (up to 100 accounts over its lifetime); the sign-in page then shows "Google hasn't verified
this app", and you continue through **Advanced → Go to Gallery Syncher (unsafe)**. That warning is about the app not
being reviewed by Google, and the app is your own.

## If something goes wrong

| What you see | Why, and what to do |
|---|---|
| "Google Cloud access blocked … enforce 2-step verification" | Turn on 2-Step Verification, wait a few minutes, reload. |
| "Access blocked: Gallery Syncher has not completed the Google verification process" | Your account isn't a test user (step 5), or the app is in Testing and you signed in with another account. |
| `This is a "Web application" client` when importing | Create a client of type Desktop app (step 6) and import that file. |
| The sign-in stops working after a week | The app is in Testing: sign in again, or publish it (above). |
