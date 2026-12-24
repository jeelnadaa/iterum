# Iterum

A Windows app that backs up your PC, helps you through a reset, and puts everything back.

**There is no app to install yet.** This repository holds the specification and an interactive design.

- [SPEC.md](SPEC.md): what Iterum does and how.
- [design/](design/DESIGN.md): the design, running in a browser with made-up data. It backs up nothing.

It comes in two looks: Full, in 3D, and Minimal, for slower PCs.

![Four screens of the design in daylight](design/pictures/day-1.jpg)

To open the design you need Node.js 22 or newer:

```
npm --prefix design install
npm --prefix design run dev
```

Then go to http://127.0.0.1:4180.
