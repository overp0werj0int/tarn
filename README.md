<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/mark-on-ink.svg">
    <img src="assets/brand/mark.svg" width="88" height="88" alt="">
  </picture>
</p>

<h1 align="center">tarn</h1>

<p align="center">A GPU-rendered spatial studio for folders of plain Markdown and Canvas files.<br>
Each note is a <code>.md</code> file and each board a <code>.canvas</code> file on your disk, so any other app can open it.</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#sync-your-devices">Sync</a> ·
  <a href="#use-it-with-your-ai-tools">MCP server</a> ·
  <a href="#inspiration--acknowledgements">Acknowledgements</a>
</p>

## What you get

Tarn is written in Rust on the Rune GPU UI framework. It opens a folder and works on the files in it. There is no database, no import step and no lock-in.

### Ways to see one note

- **Source.** Markdown with its syntax highlighted as you type. A floating toolbar formats text and inserts links, lists, tasks, code and images.
- **Edit.** A live WYSIWYM editor. Every block renders like the preview, and the block you are in stays editable in place.
- **Preview.** A reading page, with a Typeset layout in the manner of Tufte and LaTeX article typography.
- **Mind map.** The note's headings and lists as a tidy tree you can edit, drag and fold.
- **Board.** The same note as a Kanban board, or as radial Dither and Amoeba layouts.

### Space and files

- **Infinite canvas.** `.canvas` files with cards, shapes and pen strokes. Lift blocks out of a note onto a canvas and put them back, and string cards into Story Paths that play in order or export as prose.
- **Attachments Gallery.** Every file in `Attachments/`, with the notes that use it.
- **Links, search and tags.** `[[Note name]]` links that survive renames, a fuzzy quick switcher (`Ctrl+Shift+O`), a command palette (`Ctrl+K`), search across notes (`Ctrl+Shift+F`) and tag lists.
- **Locked notes.** A note can have its own password. It stays encrypted on disk and in sync.
- **Sync.** Object storage that you control, with optional encryption.
- **Focus and themes.** Zen mode (`Ctrl+.`), paragraph focus, light and dark themes, and your Omarchy theme on Omarchy.
- **CLI and MCP server.** Read, search, edit and move notes and canvases from a shell or from an AI app.

<table>
  <tr>
    <td><img src="site/assets/editor-light.png" alt="Source mode in the light theme, with the file tree, the formatting toolbar, syntax-highlighted Markdown and the outline."></td>
    <td><img src="site/assets/edit-light.png" alt="Edit mode in the light theme, rendering surrounding blocks like preview while the active heading edits in place."></td>
  </tr>
  <tr>
    <td align="center">Source, light</td>
    <td align="center">Edit, live WYSIWYM</td>
  </tr>
  <tr>
    <td><img src="site/assets/preview-dark.png" alt="Preview mode in the dark theme, showing a native Mermaid flowchart, the file tree, the outline and backlinks."></td>
    <td><img src="site/assets/typeset-light.png" alt="Typeset preview layout in the light theme, set in Latin Modern Roman with right-margin sidenotes and a page canon figure."></td>
  </tr>
  <tr>
    <td align="center">Preview, dark</td>
    <td align="center">Typeset preview</td>
  </tr>
  <tr>
    <td><img src="site/assets/map-light.png" alt="Mind map mode in the light theme, showing balanced branches, an image card, a code card, a quote card and a folded section."></td>
    <td><img src="site/assets/canvas-light.png" alt="Infinite canvas in the light theme, showing live Typeset preview, Mind map, Board, Edit and Preview cards linked with a Story Path."></td>
  </tr>
  <tr>
    <td align="center">Mind map</td>
    <td align="center">Infinite canvas</td>
  </tr>
  <tr>
    <td><img src="site/assets/board-columns-dark.png" alt="Board mode in the dark theme, showing Kanban columns, tag badges, subtask progress dots and embedded images."></td>
    <td><img src="site/assets/board-dither-light.png" alt="Board mode in the radial Dither layout in the light theme, with priority rings and tag sectors."></td>
  </tr>
  <tr>
    <td align="center">Board, columns</td>
    <td align="center">Board, radial Dither</td>
  </tr>
  <tr>
    <td><img src="site/assets/board-amoeba-dark.png" alt="Board mode in the radial Amoeba layout in the dark theme, with organic dotted contours and tag sectors."></td>
    <td><img src="site/assets/focus-mode.png" alt="Zen mode with paragraph focus in the light theme, hiding all chrome and dimming inactive paragraphs."></td>
  </tr>
  <tr>
    <td align="center">Board, radial Amoeba</td>
    <td align="center">Zen and paragraph focus</td>
  </tr>
</table>

## Install

Tarn is pre-release and has no published builds yet, so build it from source. You need Rust and, on Linux, the `libxkbcommon` and `wayland` development packages. `rustup` installs the pinned toolchain on the first build.

```sh
git clone https://github.com/overp0werj0int/tarn
cd tarn/desktop
./install.sh        # builds, then installs tarn, its icon and a launcher entry for your user
tarn ~/notes        # or open Tarn from the app launcher
```

Rune also targets macOS and Windows, but Tarn is tested on Linux only. See [`desktop/README.md`](desktop/README.md).

### Coming from Quire

The first run copies your settings, shortcuts and sync records from `~/.config/quire` to `~/.config/tarn`, and leaves the old folder alone. Folders that already sync keep their `quire/<folder name>/` remote folder, and notes locked in Quire open with the same password. Change these yourself:

- MCP client configurations: the command is now `tarn`.
- `QUIRE_*` environment variables are now `TARN_*`, and `quire://` links are now `tarn://`.
- A second device that joins an old remote folder needs **Remote folder** set to the same `quire/<folder name>/`.

## Use it with your AI tools

Turn on the server in Settings, MCP. Then paste the client configuration from that page into your AI app. With the stdio transport, the AI app starts Tarn's helper itself:

```json
{
  "mcpServers": {
    "tarn": { "command": "tarn", "args": ["mcp", "--folder", "/path/to/notes"] }
  }
}
```

Access is read-only by default. Each tool has its own switch, and hidden folders stay out of listings and search. The HTTP transport serves `http://127.0.0.1:3917/mcp` while the app is open and needs the access token from Settings.

## Sync your devices

Tarn keeps a copy of your notes in object storage that you control, so a note you write on one machine opens on another.

1. Make a bucket at your provider and an access key for it.
2. Open Settings, Sync & backup, and select the provider.
3. Fill in the bucket and the key.
4. Select **Test connection**. Sync starts when the test passes.

Tarn works with Amazon S3, Hetzner, Azure Blob Storage, Google Cloud Storage, Cloudflare R2, Backblaze B2, DigitalOcean Spaces, Wasabi, Scaleway, OVHcloud and any other S3-compatible server, such as MinIO.

- **Encrypt before upload** encrypts each note with AES-256-GCM before upload. The key comes from your passphrase, so the provider stores neither note names nor note text. If you lose the passphrase, nobody can open the remote copy.
- **When to sync** is **On save**, **Every 5 min** or **Manually**. **Sync now** is also in the command palette.
- When two devices change the same note, Tarn keeps both versions. The other device's text goes to `<name> (conflict <device>).md` next to the note.
- Images in the notes folder sync too, up to 50 MB each.
- Folders sync too, empty ones included. A note or a folder that you delete on one device moves to `.trash` on the other devices.

Each notes folder syncs to its own remote folder, `tarn/<folder name>/` unless you set another one in **Remote folder**. To sync one notes folder between two devices, give it the same remote folder on both.

[`SYNC.md`](SYNC.md) describes the remote format, so other tools can read and write it.

## Command line

`tarn ls`, `outline`, `read`, `search`, `edit`, `move`, `canvas` and `open` work on a notes folder without opening the window. `tarn --help` lists their options, and [`skills/tarn/SKILL.md`](skills/tarn/SKILL.md) teaches an agent to use them.

## Not in this version

- With "Ask before changes" on, MCP tools that write return an error, because there is no approval prompt yet.
- macOS and Windows are not tested.

## In this repository

| Folder | What it holds |
| --- | --- |
| [`crates/tarn-core/`](crates/tarn-core) | The UI-free core: Markdown, boards, maps, canvases, locking and sync. |
| [`desktop/`](desktop) | The desktop app, in Rust with Rune. |
| [`site/`](site) | The website, static files served by GitHub Pages. |
| [`design/`](design) | The desktop design-system reference in [`design/system/`](design/system), alongside the historical `Tarn.dc.html` prototype. |
| [`assets/`](assets) | The brand marks and the fonts, which keep their SIL Open Font License. |

To change the code, start with [`ARCHITECTURE.md`](ARCHITECTURE.md). It explains how the desktop app is built.

## Inspiration & Acknowledgements

Tarn started from **[Quire](https://github.com/bjarneo/quire)** by the Quire authors, a plain editor for folders of Markdown files, released under the MIT license. Much of Tarn's editor, sync format and locked-note format began there.

The reading and writing experience draws on **omarky**, a Markdown reader and writer. [`docs/reader-writer/`](docs/reader-writer/README.md) records what Tarn took from it and how it was adapted.

## License

Tarn is MIT licensed. [`LICENSE`](LICENSE) keeps the original Quire copyright notice beside Tarn's.
