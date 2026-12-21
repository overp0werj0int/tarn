# Tarn website

This folder is the promotional site for Tarn. It is plain HTML, CSS and JavaScript with no build step. GitHub Pages serves it as it is.

## Files

| Path | Content |
| --- | --- |
| `index.html` | The page. |
| `styles.css` | All styles. Colours and type follow `design/Tarn.dc.html`. |
| `site.js` | Repository links, the theme switch, the screenshot switches and the copy button. |
| `favicon.svg` | The app icon. It is `icon-paper.svg` in a light theme and `icon-ink.svg` in a dark theme. A media query inside the SVG switches them. |
| `favicon-32.png` | A 32 x 32 PNG of `icon-paper.svg`, for browsers without SVG icons. |
| `apple-touch-icon.png` | A 180 x 180 PNG of `icon-paper.svg` on white, for the iOS home screen. |
| `fonts/` | WOFF2 fonts and their SIL Open Font License files. |
| `assets/` | Screenshots and the social image. |
| `.nojekyll` | Stops Jekyll from processing the files on a branch deploy. |

## Preview locally

Run this command from the repository root:

```sh
python3 -m http.server -d site 8000
```

Then open <http://localhost:8000>. You can also open `site/index.html` directly in a browser.

## Set the repository URL

The repository URL is in one place: the `data-repo` attribute on the `<html>` element in `index.html`.

```html
<html lang="en" data-repo="https://github.com/overp0werj0int/tarn">
```

The page points to `https://github.com/overp0werj0int/tarn`. To move it, change that value. `site.js` builds every source, release and issue link from this value. The download buttons point to `<repo>/releases/latest`.

Social previews need absolute URLs, and a script cannot set them for crawlers. The `canonical`, `og:url`, `og:image` and `twitter:image` tags use the placeholder site URL `https://OWNER.github.io/tarn/`.

The Pages workflow replaces both placeholders at deploy time. If you deploy another way, replace them yourself. This example uses `you` as the account name:

```sh
sed -i \
  -e 's#https://github.com/OWNER/tarn#https://github.com/you/tarn#g' \
  -e 's#https://OWNER.github.io/tarn#https://you.github.io/tarn#g' \
  site/index.html
```

## Deploy with GitHub Pages

### With the workflow

The workflow is `.github/workflows/pages.yml`. It uses `actions/upload-pages-artifact` and `actions/deploy-pages` to publish the `site/` folder.

1. Push the repository to GitHub.
2. In the repository, open **Settings > Pages**.
3. Set **Source** to **GitHub Actions**.
4. Push a change under `site/` to `main`, or run the workflow from the **Actions** tab.

The workflow runs when files in `site/` or the workflow file change on `main`. If the default branch has another name, change `branches` in the workflow.

### With a gh-pages branch

1. Replace the two placeholders as shown above, and commit the change.
2. Push the `site/` folder as the root of the `gh-pages` branch:

   ```sh
   git subtree push --prefix site origin gh-pages
   ```

3. In **Settings > Pages**, set **Source** to **Deploy from a branch**.
4. Select the `gh-pages` branch and the `/ (root)` folder.

## Screenshots

The current images are reference renders from `desktop/ref/`. To use screenshots of the real app, save each new image over the file with the same name.

Keep the desktop screenshots at 1280 x 800. If you use another size, keep the 16:10 ratio, or change the `width` and `height` attributes of that image in `index.html`.

| File | What it shows | Current source |
| --- | --- | --- |
| `assets/editor-light.png` | The main window in the light theme. A note is open in source mode, with the formatting toolbar above it. The file tree is on the left. The outline and the "linked from" list are on the right. The hero and the "source" view of the editing section use it. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/editor-dark.png` | The same view in the dark theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/preview-light.png` | The same note in preview mode, light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/preview-dark.png` | The same note in preview mode, dark theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/preview-image.png` | The sample note Garden plan in preview, with a drawing of the three spring beds in `attachments/garden-beds.png`. The "image" view of the editing section uses it. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/tags.png` | The tags panel in the sidebar, with the outline and "linked from" on the right. Light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/search.png` | The search panel with a query and its results. Light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/quick-switcher.png` | The quick switcher open on `Ctrl+O`, with a short query and fuzzy matches. Light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/command-palette.png` | The command palette open on `Ctrl+P`. Light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/focus-mode.png` | Focus mode in the light theme. The page fades the edges of this image into the paper colour `#f8f5ef`, so keep the light theme. The page crops part of the empty space above the text. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/settings-appearance.png` | **Settings > Appearance**: the mode switch, the six light theme cards with Paper selected, and the first dark themes. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/settings-mcp.png` | **Settings > MCP**: the server switched on, the stdio transport, read-only access and the tool list. Light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/settings-sync.png` | **Settings > Sync & backup**: the grid of storage backends, with Hetzner selected and its region, bucket and remote folder fields. Light theme. The "backend" view of the sync section uses it. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/settings-sync-2.png` | **Settings > Sync & backup**, lower part: the access keys, the endpoint, When to sync, Encrypt before upload, Test connection, Sync now and the status "Connected. Last synced 2m ago." Light theme. The "options" view of the sync section uses it. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/welcome.png` | The welcome screen with the lockup, **Create a new folder** and **Open a folder**. Light theme. | A headless render of the desktop app at `--scale 2`, resized to 1280x800. |
| `assets/og.png` | The social image, 1200 x 630. It shows the lockup, the tagline and `editor-light.png`, like the hero. | Made with Chromium and ImageMagick. See below. |
| `assets/tarn.mp4` | The promo video, 38 seconds at 2560x1600 and 60 fps, with burnt-in captions. The "See it work" section uses it. | Recorded with `tarn --script promo.json --video raw.mp4 --fps 60 --pointer --size 1280x800 --scale 2`, then captioned with `ffmpeg drawtext`. |
| `assets/tarn-poster.png` | The poster frame of the video: the new note in preview, with its image. | A frame of the raw recording at 15.8 seconds, resized to 1280x800. |
| `assets/edit-light.png` | Edit mode (live WYSIWYM) in the light theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |
| `assets/typeset-light.png` | Typeset preview layout in the light theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |
| `assets/map-light.png` | Mind map mode in the light theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |
| `assets/board-columns-dark.png` | Board mode (Columns layout) in the dark theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |
| `assets/board-dither-light.png` | Board mode (radial Dither layout) in the light theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |
| `assets/board-amoeba-dark.png` | Board mode (radial Amoeba layout) in the dark theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |
| `assets/canvas-light.png` | Infinite canvas in the light theme, used in the root README. | Headless render of the `Field Notes` sample vault at `--scale 2`, resized to 1440x900. |

Some figures zoom into one part of their screenshot, so the text stays readable. Each zoom is set in the `style` attribute of the image in `index.html`:

- `--z` is the scale and `--at` is the fixed point. They apply at all widths. The settings and welcome figures use them.
- `--z-sm` and `--at-sm` apply at 640 px and narrower. Most figures use them.

After you replace a screenshot, check that each zoom still frames the correct part of the window.

The screenshots come from the desktop app, rendered headless at 2x and scaled to 1280x800. To scale a 2x render the same way as the other screenshots, run this command:

```sh
magick settings-sync@2x.png -filter Lanczos -resize 1280x800 -strip site/assets/settings-sync.png
```

The sync section describes sync in the desktop app, using the format in `SYNC.md`.

### Make the social image again

After you replace `assets/editor-light.png`, run these commands from the repository root. Chromium renders the card, because the wordmark needs weight 600 of the variable Instrument Sans font. ImageMagick then saves the card as an 8-bit PNG.

```sh
R=$PWD
T=$(mktemp -d)
cat > "$T/og.html" <<EOF
<!doctype html>
<meta charset="utf-8">
<style>
  @font-face { font-family: "Instrument Sans"; src: url("$R/site/fonts/instrument-sans.woff2"); font-weight: 400 700; }
  @font-face { font-family: "IBM Plex Mono"; src: url("$R/site/fonts/ibm-plex-mono-regular.woff2"); }
  html, body { margin: 0; width: 1200px; height: 630px; overflow: hidden; background: #f8f5ef; }
  .desk { position: absolute; left: 0; right: 0; top: 380px; bottom: 0; background: #dcd6ca; }
  .lockup { position: absolute; left: 60px; top: 52px; display: flex; align-items: center; gap: calc(0.923em / 4);
    font: 600 112px/0.9 "Instrument Sans"; letter-spacing: -0.05em; color: #2a2723; }
  .lockup img { display: block; height: 1.108em; }
  .tagline { position: absolute; left: 66px; top: 186px; font: 24px "IBM Plex Mono"; color: #5b554d; }
  .shot { position: absolute; left: 64px; top: 252px; width: 1072px; border-radius: 10px; overflow: hidden;
    box-shadow: 0 0 0 1px rgba(30,20,5,.1), 0 30px 70px -20px rgba(40,28,10,.4), 0 8px 20px -8px rgba(40,28,10,.18); }
  .shot img { display: block; width: 100%; }
</style>
<div class="desk"></div>
<div class="lockup"><img src="$R/assets/brand/lockup-light.svg" alt=""></div>
<div class="tagline">A plain editor for folders of Markdown files.</div>
<div class="shot"><img src="$R/site/assets/editor-light.png"></div>
EOF
chromium --headless --disable-gpu --hide-scrollbars --no-first-run --user-data-dir="$T/profile" \
  --window-size=1200,630 --virtual-time-budget=3000 --screenshot="$T/og.png" "file://$T/og.html"
magick "$T/og.png" -crop 1200x630+0+0 +repage -strip -depth 8 site/assets/og.png
rm -r "$T"
```

### Make the icons again

If the brand files in `assets/brand/` change, run these commands from the repository root. Then copy the new colours into `site/favicon.svg` by hand.

```sh
magick -background none -density 960 assets/brand/icon-paper.svg -resize 32x32 -strip site/favicon-32.png
magick -background white -density 1728 assets/brand/icon-paper.svg -resize 180x180 -flatten -strip site/apple-touch-icon.png
```

## Brand

The logo comes from `assets/brand/`. The page draws the lockup as inline SVG in the header, the hero and the footer, so it follows the theme. The colours are the `--brand-*` tokens in `styles.css`, taken from `lockup-light.svg` and `lockup-dark.svg`.

The `.lockup` rule in `styles.css` sets the size from the font size of each place.

## Fonts

The page uses Newsreader, Instrument Sans and IBM Plex Mono. The font specimens use Courier Prime and Spline Sans Mono. The WOFF2 files come from the TTF files in `assets/fonts/`, converted with `woff2_compress` and not subset. Each font has its licence file in `fonts/`.

## Text style

Write new copy in short, active sentences in the present tense. Do not use em dashes, semicolons or exclamation marks. Claim only features that the app has today.
