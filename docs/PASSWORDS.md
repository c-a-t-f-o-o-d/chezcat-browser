# Local passwords

[Home](../README.md) · [Capabilities](CAPABILITIES.md) · [Build guide](BUILDING.md) · [Security](../SECURITY.md)

The native password manager stores sign-ins in the current browser profile on
Windows. It has no ChezCat account, synchronization service or network upload.
It is included in the
[0.87.0-alpha.1 Windows prerelease](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/tag/v0.87.0-alpha.1).

## Use the manager

Open **Menu → Passwords**, or **Settings → Manage saved passwords**. Search by
website or username, select a record, and choose the action you need.

| Action | Behavior |
| :--- | :--- |
| Add password | Enter a website, username and password, then select Save. Add refuses to replace a saved record for the same site and username; use system-verified Edit for that. Closing or canceling the editor saves nothing. |
| Show password | Verify the current Windows account password in the system dialog. The selected password is visible for up to 30 seconds. Hide, window/tab changes and navigation hide it sooner. |
| Copy password | Complete a new system verification. ChezCat places the password on the clipboard with Windows history/cloud exclusion markers and attempts to clear it after 30 seconds if the clipboard is unchanged. Closing that window attempts an earlier clear. |
| Edit | Complete system verification, then change the website, username or password. Leaving the password field blank keeps its existing value. Save commits the change. |
| Delete | Confirm removal, then verify the current Windows account password in the system dialog. Only that selected local record is removed. This does not delete the website account. |
| Fill on this page | Complete system verification. ChezCat fills an eligible form for the exact saved site and leaves submission to you. |
| Reload | Reopen the local vault after another browser window changes it or after resolving an access error. |

The password editor stays masked, including when text is selected. Ctrl+C and
Ctrl+X do not copy its contents. Paste works through the ordinary guarded native
clipboard path. Saved-password copying uses the separate Copy password action.

<a id="use-a-separate-development-profile"></a>

### Use a separate profile

After extracting the [Windows runtime bundle](https://github.com/c-a-t-f-o-o-d/chezcat-browser/releases/download/v0.87.0-alpha.1/ChezCat-windows-x64.zip)
or following the [build guide](BUILDING.md), launch the executable beside its
matching resources with a dedicated profile directory:

```powershell
.\ChezCat.exe --profile-dir "$env:LOCALAPPDATA\ChezCat\PasswordReview"
```

Reopen the same directory to check that a saved test sign-in persists. A different
profile directory creates an independent vault on its first successful save.
The `--no-profile` option does not provide persistent password storage.

## Save and fill on websites

After an eligible native sign-in submission, ChezCat can offer **Save sign-in**
or **Update password**. The website is shown explicitly. Nothing is persisted
until you choose Save or Update; **Not now** discards the offer. An unchanged
sign-in that is already saved does not prompt again.

This initial form integration is deliberately limited to an unambiguous,
visible, editable password input in an **HTTPS, same-origin POST form**. It
respects `autocomplete=off` and does not fill `autocomplete=new-password`
controls. It refuses cross-origin actions, conflicting submit-button overrides,
ambiguous usernames and multiple password fields. Filling refuses an already
populated password field.
A username must be empty or already match the selected saved record. A single
email-type username is supported when its value is a valid email address. Form
and navigation identities are checked again after system authentication and after
username event handlers, before any password is inserted.

Origins match by scheme, host and effective port. A credential for
`https://example.com` does not match `https://login.example.com`, HTTP, or a
nondefault port. URLs entered manually are reduced to their origin; paths,
queries and fragments do not broaden matching. Manual records may use literal
HTTP loopback origins for local development, but automatic form integration
still requires HTTPS.

The browser's current form subset does not support every input type or sign-in
flow. Multiple-address email controls, script-only/SPA submissions, multi-step
flows, iframes, automatic page-load fill and password-change generation are outside
this initial integration. Manual record management remains available.

## Storage and key protection

On its first successful save, each new profile vault generates its own
**random 256-bit AES key** using the
operating system's cryptographic random source. There is no shared key in the
program, and keys are not derived from usernames, device names or fingerprints.
Reopening an existing vault reuses its protected key; every encrypted write
uses a freshly generated 96-bit nonce and a full 128-bit authentication tag.

**AES-256-GCM** encrypts and authenticates the saved sites, usernames and passwords.
The file header, including its wrapped key, is authenticated too. Windows
**DPAPI in current-user scope** wraps the vault key separately. ChezCat neither
uses machine-wide DPAPI scope nor saves the Windows account password.

The vault sits beside the selected profile file, with `.passwords.vault`
appended to its complete filename. Ordinary preferences, history and downloads
retain their existing storage behavior. Temporary vault files contain encrypted
snapshots, and writes use exclusive locking, current-file checks and staged
replacement. A corrupt, inaccessible, foreign-user or changed vault is reported
as an error; it is never silently replaced with an empty writable store.

The system prompt verifies a nonempty password for the **current Windows
account**, not another account. Each successful prompt authorizes only the
selected reveal, copy, edit, fill or confirmed delete operation in its original tab and panel.
Cancellation and stale results confer no authorization. Windows Hello/PIN and
non-password credential providers are not supported by this first implementation.

Microsoft documents that current-user DPAPI normally also requires the original
computer, with exceptions such as domain roaming profiles. Independent new
vaults generate independent keys; copying an existing vault does not generate a
new key or establish strict hardware binding. Loss of the Windows protection
context can make the saved records unrecoverable. There is no export or account
recovery feature in this version.

## Security limits

ChezCat and its original cryptographic implementation remain experimental and
have not undergone an independent security audit. AES-256-GCM describes the
algorithm and key size; it is not a FIPS validation or a security certification.
The system verification dialog is an access control for native UI actions. It
is not protection against malicious code already running as the same Windows
user or an administrator who controls the process.

Decrypted vault data is released when the password panel closes. Owned secret
buffers, temporary credentials and AES key schedules receive best-effort
cleanup. Complete erasure of compiler-generated copies, OS state, swap, dumps
or CPU registers is not guaranteed.

Windows clipboard exclusion formats prevent inclusion in the Windows history
and cloud clipboard according to the documented API. The current clipboard is
still readable by software with clipboard access, and third-party clipboard
managers may not honor those markers. Copying is always an explicit action
following system verification. The 30-second timer runs in the browser UI; a
busy clipboard or a stopped browser can delay or prevent clearing. ChezCat checks
the clipboard owner and change sequence before clearing, so it leaves later
clipboard contents alone. This is not protection from other applications that
read or retain the password before it is cleared.

### Platform references

- [Microsoft: current-user DPAPI and roaming exceptions](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
- [Microsoft: native Windows credential dialog](https://learn.microsoft.com/en-us/windows/win32/api/wincred/nf-wincred-creduipromptforwindowscredentialsw)
- [Microsoft: clipboard history and cloud exclusion formats](https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats)
