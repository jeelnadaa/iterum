# How Iterum is tested

Most tests run on a **made-up PC**: a temporary folder that plays `C:` and `D:`, a file that describes its drives, hardware and installed apps, and a key below `HKCU\Software\IterumTest`. Nothing is installed, and the real PC stays as it is.

| Tests | What they show | Run them |
| --- | --- | --- |
| Format | Every byte comes back. Damage, wrong passphrases, cut-off writes and hostile archives are noticed. | `cargo test -p iterum-format` |
| Engine | Scan, backup, restore, undo, vault, rescue, sharing. A planted list of things must all turn up. A program is stopped at every step of a restore and continues. | `cargo test -p iterum-core` |
| Tools | The command line and the recovery tool, as programs. | `cargo test -p iterum-cli -p iterum-recover` |
| Online storage | A backup in a real S3 server and back. | see below |
| Window | The real program, clicked and typed into, on two made-up PCs. Then every page in five sizes, by day and night. | see below |

## Real Windows

`crates/core/tests/windows.rs` installs and removes real apps, a driver, a Windows feature and a small Linux, through the real helper. `scripts/check-release.mjs` installs a release, updates it and removes it. Both change the PC, so they refuse to start unless `ITERUM_THROWAWAY_PC=yes` is set. GitHub runs them on machines that are deleted afterwards. **Don't run them on your own PC.**

## The window

```
npm run tauri -w iterum -- build --debug --no-bundle
cargo build -p iterum-core --example made_up
npm run test -w iterum
```

`ITERUM_SHOTS=<folder>` keeps pictures. `ITERUM_EXE` tests another build.

## Online storage

```
cargo install s3s-fs --features binary --locked
$env:ITERUM_S3_SERVER = "$HOME\.cargo\bin\s3s-fs.exe"
cargo test -p iterum-core --test s3 -- --ignored
```

## A made-up PC to click through

```
cargo run -p iterum-core --example made_up -- make C:\Temp\made-up
$env:ITERUM_MACHINE = "C:\Temp\made-up\old.json"; $env:ITERUM_DATA = "C:\Temp\made-up\data"
npm run app
```

Afterwards, `made_up -- clear C:\Temp\made-up` removes its registry key.
