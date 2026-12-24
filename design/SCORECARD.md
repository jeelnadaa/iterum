# Scorecard: Iterum design

24 December 2026, round 2: approved by the user, Minimal look added. **Self-review**: the agent that built this also scored it, in the same session. Nobody independent has reviewed it yet. Lines that could not be verified are capped at 6.

Open blockers: none known.

## What was asked

| Request | Score | Evidence |
|---|---|---|
| Spec: updater that checks GitHub releases and updates by itself | 9 | SPEC.md 21.1 and 21.2, plus related sections and decision 20 |
| Complete design for the app | 8 | Every section of the spec has pages; 42 routes looked at by day, about 12 at night |
| 3D, typography, motion on tap, hover and page change | 9 | Pin bed, 9 scenes, wave page change, reactive titles |
| Original, and not a copy of Doorman | 8 | No doors, eyes, palette, fonts or label effect from it. "Never seen before" cannot be proven |
| A Minimal look for low-end PCs | 9 | About 60 ms of work per page change against about 1,400 ms. Tested with limited memory, few cores, no graphics card and a 12 times slower processor, all simulated |
| Desktop only | 9 | Looked at 1100x700, 1440x900 and 1920x1080 |

## Quality

| Line | Score | Evidence |
|---|---|---|
| Clarity | 8 | Each title states the situation, one main action |
| Typography | 9 | Contrast axis tied to size, no label shifts |
| Colour | 9 | Lowest text contrast 5.28:1 day, 5.9:1 night |
| Consistency | 8 | One set of controls and tokens |
| Accessibility | 8 | Keyboard, focus, reduced motion, no WebGL and contrast themes checked. No screen reader was used |
| Function | 8 | Main journeys clicked through by script. Data is made up |
| Performance | 8 | Full: about 14 ms a frame on Intel UHD, headless. Minimal: no drawing between pictures |
| Sound | 6 | Unverified: the agent cannot hear it |

**Overall: 8.4.** Weakest: sound (6).

## Checks

| Check | Result |
|---|---|
| Type check and production build | Passed |
| DENT page check, 11 pages, built version | Passed on 10. On Tasks it reports the file input as unstyled; that input is invisible on purpose, under a styled drop area |
| Text contrast, control names, duplicate ids, overflow, both themes | Passed |
| Keyboard, focus return, reduced motion, no WebGL | Passed |
| Journeys: retry, unlock, wrong passphrase, search, update, wipe | Passed |
| Listening to the sounds | Not run |
| Screen reader | Not run |
| Real people using it | Not run |
| Both looks: journeys, keyboard, contrast in day and night | Passed |
| Automatic choice, switching back and forth, Undo message | Passed |
| A real low-end PC | Not run |
| WebView2 and other graphics cards | Not run |

## Would help most

1. Listen to the sounds at normal volume and set the levels.
2. Go through Restore with Narrator or NVDA.
3. Try both looks inside WebView2 on a weak laptop.
