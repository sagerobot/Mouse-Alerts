# The project drawer and icon

The user has a chat window for each agent. Next to it, a drawer can slide out with buttons and controls for the project. You make it by writing one file; there is nothing to install or restart.

- The file: `.mouse-alerts/drawer.json` in the root of the project (where `.git` is). It shows up within seconds.
- Any agent in the project can change it. Read it first, and keep what others put there.
- Put in what the user will want again: launching the app, opening a page or a report, a request they often make, a value they like to tune. Not every project needs one. Five good things beat twenty.
- Use short, plain labels. The user may not be technical.

```json
{
  "title": "My game",
  "items": [
    { "type": "run", "label": "Start the game", "icon": "🎮", "run": "npm start", "in": "game", "hint": "Opens in its own window" },
    { "type": "run", "label": "Pick a level to edit", "run": "\"Edit a level.bat\"", "terminal": true },
    { "type": "open", "label": "Test report", "icon": "📄", "target": "reports/latest.html" },
    { "type": "ask", "label": "Play-test it", "icon": "🧪", "text": "Play-test the current build and tell me the three worst problems." },
    { "type": "heading", "label": "Tuning" },
    { "type": "switch", "label": "Night mode", "file": "config/dev.json", "key": "render.night" },
    { "type": "slider", "label": "Speed", "file": "config/dev.json", "key": "player.speed", "min": 1, "max": 10, "step": 0.5 },
    { "type": "choice", "label": "Quality", "file": "config/dev.json", "key": "quality", "options": ["low", "high"] },
    { "type": "status", "label": "Last build", "file": ".mouse-alerts/build.txt" },
    { "type": "picture", "label": "Latest render", "file": "art/latest.png" }
  ]
}
```

| type | what it does |
|---|---|
| `run` | Runs `run` with cmd.exe on Windows, hidden, in the folder `in` (default: the project). `"terminal": true` gives it a window, for one that asks something. |
| `open` | Opens `target`: an `http(s)` address, or a file of the project in its usual program. |
| `ask` | Sends `text` to the agent whose chat is open. Write it so that any agent understands it. |
| `switch`, `slider`, `choice` | Change one value that is already in a JSON file of the project. `key` is the way to it, with dots. The rest of the file stays as it is. The program has to read that file; for one that doesn't, make a small file for it. |
| `status` | Shows the start of a text file, or with `key` a value of a JSON file. Have your script write it. |
| `picture` | Shows a PNG, JPG, GIF or WebP, and follows it when it changes. |
| `heading` | A line to group what comes after it. |

`icon` (an emoji) and `hint` (a few words under the label) are optional. All paths are inside the project, with `/`.

The first time the user clicks a `run` or an `open` of a file, they see exactly what it does and have to agree. When you change the command, they are asked again. So keep commands short and readable: put the long part in a script.

## The project's icon

The user has a round bubble for each chat, with the project's icon on it. That is how they tell projects apart, so check it when you set up the drawer, or when they ask for it.

- Mouse Alerts finds one by itself: a file called `icon`, `app-icon`, `favicon`, `logo` or `icon-small` (SVG, PNG, ICO or WebP), up to four folders deep, the one nearest the root first.
- To make sure it is the right one, copy the project's real icon to `.mouse-alerts/icon.svg`, `.png`, `.ico` or `.webp`. That one always wins over what it would find, and shows up within seconds. Only one of them, 1 MB at most.
- Look for the real one first: the app icon in the build settings (Tauri `icons/`, Electron, Android `mipmap`, a Godot `project.godot`), the site's favicon or its manifest, a logo in the README. Look at the picture before you copy it. An icon a framework came with isn't the project's.
- Best is a square picture of 128 to 512 pixels that is still clear when it is small. Of a wide logo with words, take only the symbol. It is cropped to a circle or another round shape.
- Copy it, don't move it, and leave the original as it is. If the project has no icon, don't make one up: say so, and offer to draw one.
- A picture or an emoji that the user picked in the app itself (… in the chat) wins over all of this.

Afterwards, tell the user what you put in the drawer. If something in it is wrong, the drawer says so, in the item or at the top.
