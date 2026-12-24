# Iterum

A Windows app that backs up your PC, helps you through a reset, and puts everything back.

**There is nothing to download yet.** The app runs from source; an installer is next. It is experimental, and nobody independent has reviewed its security. [PROGRESS.md](PROGRESS.md) says what works and how well each part has been tested.

- [SPEC.md](SPEC.md): what Iterum does and how.
- [app/](app): the window.
- [crates/](crates): the engine, the command line, the elevated helper and the recovery tool, in Rust.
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
