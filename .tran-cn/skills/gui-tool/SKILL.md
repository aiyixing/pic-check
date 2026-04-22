---
name: gui-tool
description: Interact with the desktop GUI — take screenshots, list/raise windows, move/click mouse, type text, press key combos, clipboard operations. Use when you need to see the screen, find windows, click on things, type into applications, automate any GUI interaction, or manage clipboard content. All commands return JSON.
---

# gui-tool

Desktop GUI automation CLI. All commands return JSON to stdout (errors to stderr).

```bash
# Full screen screenshot
gui-tool screenshot --output /tmp/screen.png

# Screenshot a specific window by ID
gui-tool screenshot --window-id 123 --output /tmp/app.png

# Screenshot a specific window by title
gui-tool screenshot --window "Firefox" --output /tmp/firefox.png

# Screenshot with grid overlay
gui-tool screenshot --window-id 123 --grid --output /tmp/grid.png

# Custom grid density (columns x rows)
gui-tool screenshot --window "Firefox" --grid 6x4 --output /tmp/grid.png

# Zoom into a specific cell
gui-tool screenshot --window-id 123 --grid --cell B2 --output /tmp/zoom.png

# Restore minimized window and take screenshot
gui-tool screenshot --window "Notepad" --restore --output /tmp/restore.png

# Maximize window and take screenshot
gui-tool screenshot --window "Firefox" --maximize --output /tmp/maximize.png

# Bring window to foreground and take screenshot
gui-tool screenshot --window "Chrome" --foreground --output /tmp/foreground.png

# List all open windows (IDs, titles, PIDs, process names, and bounds)
gui-tool windows list

# Raise a window by ID (get IDs from windows list)
gui-tool windows raise 1234567

# Mouse operations
gui-tool mouse click                                 # click at current position
gui-tool mouse click --button right                  # right-click
gui-tool mouse move 500 300                         # move to absolute coordinates
gui-tool mouse move 100 200 --window-id 123         # move relative to window

# Click at a specific grid cell
gui-tool mouse move --cell B2 --window-id 123
gui-tool mouse click --window-id 123

# Recursive cell targeting (cell C1 within cell B2)
gui-tool mouse move --cell B2.C1 --window-id 123

# Between-cell targeting
gui-tool mouse click --cell D3+E3 --window-id 123   # horizontal
gui-tool mouse click --cell D3+D4 --window-id 123   # vertical
gui-tool mouse click --cell D3+E4 --window-id 123   # diagonal

# Keyboard operations
gui-tool key type "hello" --window-id 123            # type text
gui-tool key press "ctrl+a" --window-id 123          # key combo

# Clipboard operations
gui-tool clipboard get                               # get clipboard content
gui-tool clipboard set "text to copy"                # set clipboard content

# Show version information
gui-tool version
```

---

## Output format

All commands return JSON to stdout on success:
```json
{"status":"success", ...}
```

Errors go to stderr as JSON:
```json
{"status":"error","message":"..."}
```

## Grid Targeting

No pixel coordinates exist. The grid is the only way to click. Each cell has a red crosshair (+) at its center — a click on that cell lands **exactly on that crosshair, nowhere else**. If the crosshair isn't on your target, the click will miss. Zoom until a crosshair sits directly on the target.

### Orient → Zoom → Click → Verify

**Orient.** Take a grid screenshot. Identify which cell contains your target and note where within that cell it sits (e.g. "the button is in D1, near the bottom-left").

**Zoom.** Crop into that cell to get a sub-grid. Pick the sub-cell matching your position note — don't re-read text or hunt for icons in zoomed views, they'll be blurry. Translate spatially: "bottom-left of D1" → sub-cell B5 or C5. Keep zooming (append with dots: `D1.C5.F3`) until a crosshair is on the target. 2–3 levels is typical.

**Click.** `gui-tool mouse click --cell D1.C5 --window-id 123`

**Verify.** Zoom into the area you just clicked to check the result — a full-page screenshot is too small to see subtle state changes (button color, focus ring, selection highlight). If the click missed, re-orient from scratch — the screen state may have changed.

### Navigating Without Zooming Out

Zoomed views show **dimmed context from adjacent parent cells with their labels visible**. If your target is in a neighboring cell, reference it directly — do not zoom all the way out:

```bash
# Zoomed into G1, but target is actually in H1 (visible in dimmed context)
# WRONG: take a fresh full-grid screenshot and start over
# RIGHT: just use H1 directly
gui-tool screenshot --window-id 123 --grid --cell H1 --output /tmp/zoom.png
```

Only take a fresh full-grid screenshot (no `--cell`) when the screen has changed (after clicking, typing, or switching windows) or when you're genuinely lost.

### Dot Notation

`B2.C1` = sub-cell C1 within parent B2. Change the last segment to try a neighbor at the same depth (`B2.D2`). Append to go deeper (`B2.C1.F3`).

### Small Icons and Buttons

Tiny targets (like/dislike buttons, close icons, checkboxes) need 3+ zoom levels. On the first zoom, note the icon's position carefully — at deeper zooms it becomes a few blurry pixels. Trust your spatial note, not what the zoomed crop looks like.

## Precision Targeting (Grid Workflow)

The grid system eliminates pixel coordinate guessing. The agent reads cell labels from images instead of computing coordinates.

### Grid Cell Labels

- Columns: A, B, C... (up to 26 columns, A-Z)
- Rows: 1, 2, 3... (up to 9 rows)
- Cell format: <Column><Row>, e.g., A1, B2, C3

### Grid Size Limits

| Type | Range | Description |
|------|-------|-------------|
| Auto-generated | 3-8 cols × 3-6 rows | Auto-calculated based on image size |
| Manual specified | 1-26 cols × 1-9 rows | User customizable |

### Step 1: Get a grid view
```bash
gui-tool screenshot --window-id 123 --grid --output /tmp/grid.png
```
The screenshot has a labeled grid overlay (auto-scaled, e.g., 8x6).

### Step 2: Identify the target cell
Read the grid image. Find which cell contains your target (e.g., the button is in B2).

### Step 3: Zoom if needed
If the target is small within the cell, zoom into it:
```bash
gui-tool screenshot --window-id 123 --grid --cell B2 --output /tmp/zoom.png
```
This crops to cell B2 and draws a new sub-grid. Find the sub-cell (e.g., C1).

You can zoom multiple levels with dot notation:
```bash
gui-tool screenshot --window-id 123 --grid --cell B2.C1 --output /tmp/zoom2.png
```

### Step 4: Click
```bash
gui-tool mouse move --cell B2.C1 --window-id 123
gui-tool mouse click --window-id 123
```
The tool calculates the center of cell C1 within cell B2 and moves there.

### Key rules
- **No pixel math.** Cell references from grid images map directly to mouse positions.
- **Default grid is auto-scaled (3-8 cols × 3-6 rows).** Grid density auto-scales for zoomed crops — you don't need to track it.
- **Dot notation for recursive zoom.** `B2.C1` means "cell C1 within cell B2."
- **Zoom out by shortening the chain.** If `--cell A2.B3` was wrong, just use `--cell A2` to go back one level.
- **Zoom is instant.** Screenshots are cached — zooming into different cells reuses the same image.

## Common patterns

**See what's on screen:**
```bash
gui-tool screenshot --output /tmp/screen.png
```
Then read the screenshot image to see the desktop.

**See a specific window (cropped):**
```bash
gui-tool screenshot --window-id 2045481940 --output /tmp/app.png
```

**Focus and interact (no race condition):**
```bash
gui-tool mouse move 200 150 --window-id 2045481940
gui-tool mouse click --window-id 2045481940
gui-tool key type "hello" --window-id 2045481940
```

**Select all and copy from a specific window:**
```bash
gui-tool key press "ctrl+a" --window-id 2045481940
gui-tool key press "ctrl+c" --window-id 2045481940
```

**Copy and paste with clipboard:**
```bash
# Copy content to clipboard
gui-tool clipboard set "text to copy"

# Paste it
gui-tool key press "ctrl+v"

# Read clipboard content
gui-tool clipboard get
```

**Copy text from screen to clipboard:**
```bash
# Select all text
gui-tool key press "ctrl+a"
# Copy to clipboard
gui-tool key press "ctrl+c"
# Get clipboard content
gui-tool clipboard get
```

## Requirements

- Linux with GNOME/Wayland, macOS 10.15+, or Windows 8+
- On Linux: user must be in `input` group, `window-calls@domandoman.xyz` extension enabled. Run `setup.sh` if not set up.
- On macOS: grant Accessibility and Screen Recording permissions to the binary in System Settings
- On Windows: no special setup required
