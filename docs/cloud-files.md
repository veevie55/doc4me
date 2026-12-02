# Open files from Google Drive and OneDrive

Doc4Me can open supported document links pasted in **File › Open**, or browse supported files in
the root of a connected Google Drive or OneDrive account. A public share link may open without
sign-in. A private file uses the provider's OAuth sign-in in your system browser.

The cloud link field accepts Google Drive file and Google Docs links, OneDrive share links, and
SharePoint-hosted OneDrive links. The provider browser lists up to 100 supported documents from
the account's root folder. Use a share link for files in another folder or a shared folder.

## Save changes

OneDrive `.docx` files save back to the same file. Google Drive represents Google Docs as native
documents; Doc4Me exports one to `.docx` for opening and editing, then Save converts it back into
that same native Google Doc. A legacy `.doc` can be opened and edited, but Save creates a `.docx`
copy in the same folder on either provider and leaves the `.doc` original untouched.

## Configure Google Drive

1. In [Google Cloud credentials](https://console.cloud.google.com/apis/credentials), enable the
   Google Drive API for a project and configure the OAuth consent screen.
2. Create an OAuth client with application type **Desktop app**.
3. Copy the **client ID** into **File › Options › Trust Center › Google Drive OAuth client ID**.
4. Keep **Allow Doc4Me to use online services** on when opening a cloud file.

Doc4Me requests `drive.readonly` to open files. The first time you save, it asks for the broader
`drive` permission needed to write files. It uses PKCE with Google's desktop loopback redirect and
does not need the generated client secret. The first connection may show Google's unverified-app
warning until the OAuth app is published or your account is added as a test user.

## Configure OneDrive

1. Register an app in [Microsoft Entra](https://entra.microsoft.com/) and copy its application
   (client) ID.
2. Under **Authentication**, add the **Mobile and desktop applications** platform, register
   `http://localhost`, and enable **Allow public client flows**.
3. Add the client ID under **File › Options › Trust Center › OneDrive OAuth client ID**.
4. In **API permissions**, add Microsoft Graph delegated `Files.Read` and `Files.ReadWrite`.
5. Keep **Allow Doc4Me to use online services** on when opening a cloud file.

Doc4Me uses PKCE and the system browser. It lists, downloads, and saves `.docx` files in place.
OAuth access and refresh tokens stay in process memory and briefly appear in a private temporary
curl config during each request; Doc4Me removes that config when the request ends. Tokens aren't
saved in preferences and are discarded when you quit Doc4Me; reconnect after restarting the app.

## Supported files

The picker shows the document formats Doc4Me can open. Google Docs are exported to `.docx` before
opening. Google Sheets and Slides are not opened as documents. Cloud downloads and saves are
limited to 128 MiB per file. OneDrive checks that the file has not changed before overwriting it;
Google Drive checks the file version before saving.
