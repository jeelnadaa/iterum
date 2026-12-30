# Security

**Nobody independent has reviewed Iterum.** This page is the project's own review. If you find a problem, open an issue that says only that there is one, without details, and you will get a private way to send them.

## What it protects against

| Threat | What stands against it | Where |
| --- | --- | --- |
| A stolen backup | AES-256-GCM, encrypted names, Argon2id for the passphrase | [FORMAT.md](FORMAT.md) |
| A changed or hostile backup | Every record is authenticated. Sizes, names, paths and links are checked before anything is written. | `crates/format`, `guard.rs` |
| Backups that disappear | Iterum remembers which ones it saw and says when some are gone. | `keep.rs` |
| Ransomware | Older backups stay, trash waits seven days, and a place can be set to only add. When files stop looking like what they are, or all get a new ending, Iterum warns, pins the last good backup and refuses to clean up. | `storage.rs`, `alarm.rs` |
| Private keys that leak | A scan writes down what a key is for and its fingerprint, never the key. It enters the vault only after a yes, and returns readable only for its owner. | `keys.rs`, `keybox.rs` |
| Alerts to a phone | The texts name no files, places or accounts. Tokens and passwords are sealed by Windows, sent only to the chosen server, and never appear in an error. Redirects are not followed. | `alerts.rs` |
| A backup that can't be restored | Iterum regularly restores a sample for real and compares it. | `drill.rs` |
| Online folders | The password goes only to the address that was typed, over an encrypted connection, and never follows a redirect. Without encryption only in the home network. | `dav.rs` |
| A changed installer | Hashes and signatures are checked, again after copying it to a folder only administrators can change. | `install.rs`, `admin.rs` |
| Another program using the helper | It answers only `iterum.exe` and `iterum-cli.exe` in its own protected folder, takes a short list of operations, and checks every value again. | `admin.rs` |
| Secrets that leak | No passwords in logs or reports, private folders for temporary files, clean-up after a crash, and the clipboard is emptied. | `passwords.rs`, `vault.rs` |
| A changed update | It must carry the project's signature for exactly its version number. Older versions are not offered. | `update.rs` |
| Someone at your unlocked PC | The vault has its own lock, and closes when Windows locks or sleeps. | `vault.rs` |

## What it can't protect against

- **Malware that already runs as you** can read what you can read, also in the open vault.
- **A weak passphrase** can be guessed by someone who has the backup.
- **Whoever has the recovery key** can open everything.
- **Storage providers** see the number, size and time of objects.
- **Ransomware that waits.** The alarm compares one backup with the next. Files that are spoiled a few at a time don't raise it.
- **A PC that is off, stolen or broken** sends no alerts. Only a watchdog on another machine notices.
- **Losing both** passphrase and recovery key. There is no other way in.

## Known weak spots

- The installer has no Windows certificate, so Windows calls the publisher unknown. Each release has SHA-256 hashes and a [build attestation](https://docs.github.com/actions/security-guides/using-artifact-attestations) that ties it to this repository.
- An update is checked, then handed to the installer from a folder that your own programs can write to. Malware running as you could swap it in that moment, and you would approve it in the Windows prompt.
- The helper checks each operation by itself. It does not know the whole approved plan.
- The signing key is an encrypted secret of this repository, readable only by releases from `main`. Whoever takes over the GitHub account could sign an update.
- Text can stay in memory for a while after the vault closes. Windows may write memory to disk.

## What runs on its own

Every push goes through the tests, Clippy, CodeQL, `cargo audit` and `npm audit`, and once a week without a push. Actions are pinned to exact commits. Releases are built without a cache.
