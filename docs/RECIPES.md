# Recipes

A recipe tells Iterum how to recognise an app and which of its settings to keep. It is data: it cannot run anything, and it cannot name a place outside the folders below. The built-in ones are in [`crates/core/catalogue`](../crates/core/catalogue).

Write your own in **Settings, Iterum itself**, where you can try it before keeping it. If you don't know where an app keeps its settings, **Watch mode** can find out while you use the app once.

```yaml
schema: 1
id: my.paint-tool          # small letters, digits, dots, hyphens
name: Paint Tool
version: 1.0.0             # of this recipe
identify:
  winget: [Maker.PaintTool]
  name: '^Paint Tool'      # optional: a regular expression for the name in Installed apps
install:
  source: winget
  version_policy: latest
  destination: any         # any, parent_folder, fixed or unknown
capture:
  - role: config
    root: known_folder:roaming_app_data
    path: 'PaintTool'
    include: ['*.ini', 'brushes/**']
    exclude: ['Cache/**']
registry:
  - Software/Maker/PaintTool
closes: [painttool.exe]    # closed while its settings are written
limits:
  - 'The licence has to be entered again.'
```

| Field | Meaning |
| --- | --- |
| `capture.root` | `known_folder:` and one of `roaming_app_data`, `local_app_data`, `local_low`, `documents`, `profile`, `saved_games`, `program_data`, `pictures` |
| `capture.include`, `exclude` | Patterns below `path`. Without `include`, everything comes along. |
| `capture.secret` | Holds passwords or tokens. It only goes to the vault, and only when asked for. |
| `registry` | Keys below `HKEY_CURRENT_USER`. They must start with `Software/`. |
| `signs_in`, `licence` | Iterum adds a task to sign in or enter the licence after a restore. |
| `verify` | A program to ask for its version, to see that it works. |

Refused: unknown fields, `..`, absolute paths, a whole user folder, start-up folders, SSH and GPG folders, Windows' own credential stores, and registry keys that belong to Windows, policies or file types.

To add one to the project, put it into `catalogue/apps.yaml`, run `cargo test -p iterum-core recipes`, and say in the pull request on which version of the app you tried a backup and a restore.
