# Iterum

A Windows app that backs up your PC, helps you through a reset, and puts everything back.

**[Download the newest version](https://github.com/jeelnadaa/iterum/releases/latest)** for Windows 11. Take `Iterum-setup.exe`. It keeps itself up to date.

- **Files, apps, settings and developer tools** come back together, to the right place on the new PC.
- **Private keys** are recognised by what is inside them: SSH, GPG, app signing, certificates and keys of other backups. Iterum says what each one is for, and keeps them in an encrypted vault once you agree.
- **Is it safe to wipe?** One page says what would be lost if you reset the PC now.
- **As you work.** A few minutes after you change something, it is saved. Every file has earlier versions, also in Explorer's menu.
- **Proven, not hoped.** Once a month Iterum really restores a sample of your files, compares it and tells you.
- **It calls you** when backups stop: through ntfy, Telegram or email, and through a watchdog when the PC itself is off.
- **Ransomware:** when something starts encrypting your files, Iterum warns you and holds on to the last good backup.
- **Your storage:** a USB drive, a second disk, a network folder, S3, or a WebDAV folder such as Nextcloud. All of it is encrypted on your PC first.

Iterum is experimental, and nobody independent has reviewed its security. Keep a second copy of anything that matters. [PROGRESS.md](PROGRESS.md) says what works and how well each part has been tested.

Windows may warn about an unknown publisher, because the installer has no paid certificate. Every release lists its SHA-256 hashes, and `gh attestation verify Iterum-setup.exe --repo jeelnadaa/iterum` checks that a file was built here.

- [SPEC.md](SPEC.md): what Iterum does and how.
- [app/](app): the window.
- [crates/](crates): the engine, the command line, the elevated helper and the recovery tool, in Rust.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): how the parts fit together, and why.
- [docs/FORMAT.md](docs/FORMAT.md): the backup format, byte by byte.
- [docs/RECIPES.md](docs/RECIPES.md): teaching Iterum a new app.
- [docs/SECURITY.md](docs/SECURITY.md): what it protects against, and what it can't.
- [docs/TESTING.md](docs/TESTING.md): how it is tested.
- [design/](design/DESIGN.md): the design, running in a browser with made-up data. It backs up nothing.

It comes in two looks: Full, in 3D, and Minimal, for slower PCs.

![Four screens of the design in daylight](design/pictures/day-1.jpg)

## Run it from source

You need Windows 11, [Rust](https://rustup.rs), the Visual Studio C++ build tools and Node.js 22 or newer.

```
npm install
npm run app
```

The design alone, in a browser and with made-up data:

```
npm run design
```

Then go to http://127.0.0.1:4180.

## Tests

```
cargo test --workspace
```

They work in temporary folders and below a test key in the registry. They install nothing.

## Releases

Every push to `main` is tested on GitHub, also with real installs on a Windows that is deleted afterwards. When everything passes, GitHub counts the version up, builds and signs the installers, tries them on a clean Windows and publishes them. `[minor]` or `[major]` in a commit message counts up more than the last number. Pushes that only change documents release nothing.
