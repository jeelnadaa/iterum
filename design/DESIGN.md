# DESIGN.md: Iterum

> **Approved** on 24 December 2026. This file is the source of truth for how Iterum looks, moves, sounds and speaks. The Minimal look (section 6) was asked for with the approval and came after it.
> What the app does is in [SPEC.md](../SPEC.md). Where the two disagree, the spec wins.
> Made with [DENT](https://github.com/jeelnadaa/DENT).

![Home, wipe check, backups and restore results](pictures/day-1.jpg)

## 1. The idea

**The Imprint.** The window is a bed of about 14,000 pins, like the toy you press your hand into. Iterum remembers the shape of a PC and presses it back. So the interface is an impression: panels are pressed into the pins, and the pins rise to show what the page is about.

**The hand** is the only character. It has no face. It counts, points, holds and refuses, and every pose means something:

| Pose | Means |
|---|---|
| Fingers up | That many things need you |
| Fist inside a dial | The vault is locked |
| Open hand with a key | The vault is open |
| Holes in the palm | Items that did not come back |
| Thumb up | Done and checked |
| Thumb down | Things that will not come back |
| Finger pointing | The page wants an answer |

- **For:** one person at a Windows desktop, often stressed, about to erase their PC.
- **Mood:** tactile, blunt, warm. Never cute, never technical for show.
- **Rules:** a shape must carry information. The panel is always readable without the pins. One accent per scene. The truth, even when it is dull.
- **Platform:** Windows desktop only. Smallest window 1100 by 700.

## 2. Colour: each page relights

Changing section changes the light of the whole room (chosen by the user). One file, [palette.ts](src/bed/palette.ts), feeds both the pins and the interface.

`pin` resting pins, `raised` pins that form a shape, `hot` the one accent in it, `floor` between the pins, `paper` panels, `sunk` fields, `ink` and `ink2` text, `act` main action, `onAct` text on it. `blank` is the wipe check, the only page without colour, because that is what a wiped PC is.

### Day
| Section | pin | raised | hot | floor | paper | sunk | ink | ink2 | act | onAct |
|---|---|---|---|---|---|---|---|---|---|---|
| home | `#ff93c9` | `#d9122f` | `#fff3f8` | `#4b0717` | `#fff2f8` | `#fbdcea` | `#3b0613` | `#7a3548` | `#b50e27` | `#ffffff` |
| backups | `#2e5cff` | `#cfe6ff` | `#ff6b3d` | `#08154f` | `#eff5ff` | `#d8e5ff` | `#081341` | `#3b4a80` | `#1c3fd0` | `#ffffff` |
| restore | `#ff7d1f` | `#ffeacb` | `#6320d8` | `#4f1a00` | `#fff5e9` | `#fde2c6` | `#371300` | `#7a4722` | `#a33900` | `#ffffff` |
| pc | `#17b5a5` | `#d9fff6` | `#ff3f62` | `#02322f` | `#edfbf8` | `#cdefe9` | `#032a27` | `#2f5f5a` | `#08655c` | `#ffffff` |
| vault | `#55207c` | `#ecd0ff` | `#ffb000` | `#190528` | `#f7effd` | `#e7d6f4` | `#250838` | `#5f4274` | `#5c1f8f` | `#ffffff` |
| places | `#c3e436` | `#1c4a17` | `#ff4f2e` | `#293804` | `#f8fce6` | `#e4efbd` | `#1b2703` | `#4c5c24` | `#3f5a0c` | `#ffffff` |
| activity | `#ffd445` | `#3a2800` | `#e2203a` | `#463200` | `#fffbea` | `#f8ebb9` | `#2b2000` | `#665427` | `#604700` | `#ffffff` |
| settings | `#cdc6bc` | `#29272b` | `#ff5a1f` | `#34302b` | `#f7f5f1` | `#e6e1d8` | `#211e1b` | `#5e574f` | `#2b2825` | `#ffffff` |
| blank | `#eeeae4` | `#eeeae4` | `#e2142f` | `#77706a` | `#ffffff` | `#ece8e2` | `#1a1817` | `#5a5551` | `#b50e27` | `#ffffff` |

### Night
| Section | pin | raised | hot | floor | paper | sunk | ink | ink2 | act | onAct |
|---|---|---|---|---|---|---|---|---|---|---|
| home | `#6e1a3e` | `#ff5f73` | `#ffe9f2` | `#17030a` | `#28070f` | `#3d0e1c` | `#ffe3ee` | `#e0a3b8` | `#ff93c9` | `#3b0613` |
| backups | `#142c8c` | `#a9cdff` | `#ff7d52` | `#030823` | `#0a1236` | `#152152` | `#e4edff` | `#a9b9ea` | `#8fb0ff` | `#081341` |
| restore | `#8a3602` | `#ffd9a1` | `#a97aff` | `#1b0800` | `#271002` | `#3f1d07` | `#ffecd8` | `#e2b48f` | `#ff9d55` | `#371300` |
| pc | `#075e57` | `#a6f5e6` | `#ff6480` | `#011514` | `#04211f` | `#0b3633` | `#dffaf5` | `#94c9c1` | `#4bdccb` | `#032a27` |
| vault | `#341150` | `#d9a8ff` | `#ffc13a` | `#0c0215` | `#1c0a2b` | `#301546` | `#f5e6ff` | `#c6a4dd` | `#d3a0ff` | `#250838` |
| places | `#52650f` | `#d8f56a` | `#ff6f52` | `#0e1501` | `#172104` | `#26350b` | `#f1fad0` | `#b7c98a` | `#c3e436` | `#1b2703` |
| activity | `#7a5a08` | `#ffe07a` | `#ff5c6f` | `#171000` | `#241a02` | `#3a2b08` | `#fff3cd` | `#d7bf82` | `#ffd445` | `#2b2000` |
| settings | `#4b4641` | `#e9e3d9` | `#ff7a45` | `#0f0e0d` | `#1f1d1b` | `#312e2a` | `#f3efe9` | `#b9b1a7` | `#e9e3d9` | `#211e1b` |
| blank | `#6d6863` | `#6d6863` | `#ff4158` | `#0d0c0c` | `#1c1a19` | `#2e2b29` | `#f6f3ef` | `#bab4ae` | `#ff8a98` | `#26060c` |

At night the pointer carries a lamp that lights the pins around it.

Status, day / night: ok `#0b6238` / `#7fe0a9`, warning `#844100` / `#ffc067`, bad `#ab0f26` / `#ff9aa4`, waiting `#4b4a63` / `#c5c3e2`. Every status also has an icon and words.

Lowest measured text contrast: 5.28:1 by day, 5.9:1 at night.

## 3. Type

| Role | Font | Setting |
|---|---|---|
| Titles, tabs, navigation | **Science Gothic** (variable) | 900 at 78% width for titles, 500 at 74 to 76% for controls |
| Reading | **Radio Canada Big** | 400 to 700 |
| Paths, codes, keys | **Reddit Mono** | 400 to 500 |

- **Contrast grows with size.** Science Gothic has an axis for the difference between thick and thin strokes. Titles use 100, mid sizes 26 to 46, small text 0. Thin strokes disappear below about 30 px, so never raise it on small text.
- **Pressing harder spreads the ink.** On hover and when selected, a label goes from 500 to 900. A hidden heavy copy holds the width, so nothing moves.
- Title letters give way under the pointer, one at a time.
- Sizes: 12.8, 14, 15.7, 18.4, 24, 30.4 px. Title: `clamp(2.75rem, 1rem + 3.25vw, 5rem)`, line height 0.95.
- Icons are our own, drawn on a grid of pins ([icons.tsx](src/ui/icons.tsx)).

## 4. Layout and shape

- Bar 34 px, rail 186 px, then a panel of about 60% and a stage. Backups turns this around: stage on top, list below.
- Spacing 4, 8, 12, 16, 24, 34, 48 px. Radius 16 and 26 px as squircles, or 9 and 14 px where the browser has no squircles.
- Depth is real: buttons stand 5 px (small ones 3 px) on a darker side and go down when pressed. No blur, no glass.
- `[data-well]` marks a panel that is pressed into the bed. `[data-stage]` marks where a shape forms.

## 5. Scenes

In [scenes.ts](src/bed/scenes.ts). Each reads the same data as its panel.

| Scene | Where | Shows |
|---|---|---|
| hand | Home, results, first run and more | See the table above |
| range | Backups | One bar per backup, height is size, coloured cap means trouble |
| city | Drives | One block per drive, volume is space used, coloured means erased |
| wipe | Is it safe to wipe? | The PC as terrain. Hold the button to press it flat; what has no backup stays standing |
| route | Places | Old drive letter, a pulse, new drive letter |
| trace | Activity, PATH | One beat per entry, tall means trouble |
| vault | Notes & Vault | Fist and dial, or open hand and key |
| picture, word | My PC, Updates | A pin picture, or short text such as a version |

## 6. Two looks: Full and Minimal

![Four pages in the Minimal look](pictures/minimal.jpg)

Minimal is for slower PCs. It is a second print of the same design and not a broken Full: same pages, words, colours, type and order, so nothing has to be learned again.

| | Full | Minimal |
|---|---|---|
| Pictures | About 14,000 pins in 3D | The same shapes as printed dots. Bigger dots are shade, dots beside a shape are its shadow |
| Ground | Pins across the window | One flat colour |
| Page change | A wave | At once |
| Controls | Stand up and go down | Flat, colour changes on hover |
| Height as a measure | The block rises | The block fills up from the bottom |
| Drawing | While something moves | Once per picture |
| Graphics card | Needed | Not used |

**Settings, Look and feel, Look** has three choices, also shown on first run:

- **Automatic** (default). Minimal when the PC has 4 GB of memory or less, 2 processor cores or fewer, or no graphics card for 3D. Otherwise Full. If Full stays under about 30 frames a second with everything turned down, Iterum changes to Minimal, says so with **Undo**, and remembers it. The setting always says which look was picked and why.
- **Full.** Never changes by itself. If 3D cannot start, the page says so and shows Minimal.
- **Minimal.** The 3D code is not even loaded.

Rules for new work: a scene in [scenes.ts](src/bed/scenes.ts) serves both looks. If it uses height to say something, it must say it another way when `flat` is set. Nothing in Minimal moves, blurs or casts a soft shadow, except the icon that shows work in progress.

Measured on the built version, seven page changes at 1366 by 768:

| | Full | Minimal |
|---|---|---|
| Work for each page change | About 1,400 ms spread over the animation | About 60 ms |
| Script memory | 14 MB | 9 MB |
| Download | 428 KB | 292 KB |
| Work while idle | None | None |

## 7. Motion

| Token | Value | For |
|---|---|---|
| `--quick` | 130 ms | Colour |
| `--press` | 230 ms | Buttons |
| `--move` | 280 ms | Things that travel |
| `--slow` | 520 ms | Large pieces |
| `--spring` | `linear()` curve | The same spring the pins use, one small overshoot |

- **Page change:** a wave starts where you clicked. The pins rise through the old page, the light changes behind the crest, and they sink to show the new page. Tabs in one section make a smaller wave.
- **Hover:** pins lean away from the pointer, letters give way, labels gain weight, icon pins shrink in turn.
- **Press:** the control goes down and a ripple leaves it.
- **Idle:** the hand drums its fingers, then stops. The bed stops drawing within about 8 seconds, so an open window costs nothing.
- **Reduced motion** (Windows, or Settings, Look and feel): no waves, springs or movement. Shapes appear in place. Colour still changes.

SPEC 22.5 asks for short, useful animation. Waves never delay the work: focus moves to the new heading and keys work while they run.

## 8. Sound

Off until switched on. Made in code, no recordings ([sound.ts](src/bed/sound.ts)): a tick on hover, a low knock on press, a rustle of pins for page changes, three rising notes when something is done, two falling ones when it is wrong. Sound never carries information alone.

## 9. Voice

Plain, dry, short. Titles say the state: "Three things need you." "It's shut." "Again." Labels come from the spec, word for word. Say what is lost if a step is skipped. No exclamation marks, no blame, no promise the app cannot keep.

## 10. Screens

| Section | Pages |
|---|---|
| First run | Welcome, with recovery key |
| Home | Status, tasks, passwords, wipe check |
| Backups | List, look inside, compare, reset USB, schedule, new backup in 7 steps |
| Restore | Start, wizard, results, rescue, profiles |
| My PC | Found, drives, PATH and variables |
| Notes & Vault | Locked, list, add several, emergency access |
| Places | Where things go, templates, share my setup |
| Activity | Runs, health, undo, quarantine |
| Settings | Look and feel, updates, storage, security, Iterum itself |

`Ctrl K` finds anything. `Alt 1` to `Alt 8` open the sections. **Preview** in the bar is not part of the app: it jumps between states that are hard to reach.

## 11. Accessibility

- Target WCAG 2.2 AA. Everything works with the keyboard, focus is a 3 px ring, and it moves to the heading on a page change.
- The canvas is hidden from screen readers and ignores the pointer. Everything it shows is also written in the panel.
- Without WebGL the Minimal look takes over. In Windows contrast themes the pictures are removed.
- Native `<dialog>`, `<select>`, `<details>` and form controls, styled.

## 12. Performance

The Full look: only visible pins are sent to the graphics card, shadows use plain boxes, and nothing is drawn when nothing moves. If frames get slow the bed lowers its resolution in two steps, then changes to Minimal if the choice is Automatic. Measured in a headless browser on Intel UHD graphics at 1440 by 900: about 14 ms a frame while moving. Not measured on other hardware or inside WebView2.

## 13. Licences

| Item | Version | Licence |
|---|---|---|
| Science Gothic, Radio Canada Big, Reddit Mono | Subset files in `public/fonts` | SIL OFL 1.1, texts beside the files |
| three.js | 0.188.0 | MIT |
| React | 19.3.1 | MIT |
| Hand, scenes, icons, sounds | Made for Iterum | Part of this project |

No stock media and no generated images. The built page makes no requests to other sites.

## 14. Run it

```
npm --prefix design install
npm --prefix design run dev     # http://127.0.0.1:4180
npm --prefix design run build   # type check and build
```

Code map: `src/bed` holds both looks (`bed.ts` chooses, `pins.ts` is Full, `print.ts` is Minimal), scenes, colour and sound. `src/ui` controls and icons. `src/screens` pages. `src/data.ts` made-up data. `src/store.ts` state and paths.

## 15. Decisions

| Decision | Why | From |
|---|---|---|
| Desktop only | Iterum is a Windows app | User |
| Every page has its own light | You know where you are before you read | User |
| Touchable sound, off at first | Fits the pins, never surprises | User |
| A Minimal look for slow PCs | Iterum has to work on the PC people have | User |
| Minimal prints the same scenes as dots | One set of pictures to maintain, and it still looks like Iterum | Agent |
| Pins instead of a scene behind glass | The interface itself is the object | Agent |
| A hand, no face | Doorman already has a character with eyes. A hand can count and hold | Agent |
| Pins in front of the HTML | Panels get real shadows, text stays real text | Agent |
| No colour on the wipe page | It should feel different from every other page | Agent |

## Changelog

- 24 December 2026: first draft.
- 24 December 2026: approved. Added the Minimal look, the Look setting and the automatic choice. Large numbers no longer crowd each other.
