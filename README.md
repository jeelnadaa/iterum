# Iterum

A Windows app that backs up your PC, helps you through a reset, and puts everything back.

**There is no app to install yet.** The engine is being built: it can scan a PC, back it up, plan a restore, run it and undo it, but it has no window. [PROGRESS.md](PROGRESS.md) says what works and how well each part has been tested.

- [SPEC.md](SPEC.md): what Iterum does and how.
- [crates/](crates): the engine, in Rust.
- [design/](design/DESIGN.md): the design, running in a browser with made-up data. It backs up nothing.

It comes in two looks: Full, in 3D, and Minimal, for slower PCs.

![Four screens of the design in daylight](design/pictures/day-1.jpg)

To open the design you need Node.js 22 or newer:

```
npm --prefix design install
npm --prefix design run dev
```

Then go to http://127.0.0.1:4180.

To run the engine's tests on Windows you need Rust:

```
cargo test --workspace
```

They work in temporary folders and below a test key in the registry. They install nothing.
