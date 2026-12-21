//! Images in notes: where an image's file is, the web images the preview downloads, and the
//! images you insert, paste or drop into a note. Inserted images go to `Attachments/` in the
//! notes folder, and the note links them with a path relative to its own folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rune::{FileDialogOptions, Tx};

use crate::app::App;
use crate::md::{self, Img};

/// The folder inside the notes folder that takes inserted images.
pub const ATTACHMENTS: &str = "Attachments";
/// How many image files stay loaded before those no view still shows are let go.
const KEEP_FILES: usize = 96;
/// Larger files neither insert nor sync.
pub const MAX_BYTES: u64 = tarn_core::vault::MAX_IMAGE_BYTES;

/// Where an image's pixels come from.
pub enum Source {
    File(PathBuf),
    Url(String),
    /// No file at the path the note gives.
    Missing(String),
}

/// A web image: on its way, here, or failed.
#[derive(Clone)]
pub enum Remote {
    Loading,
    Ready(rune::Image),
    Failed(String),
}

/// The image cache and the web images, made when the app gets its waker.
#[derive(Default)]
pub struct Images {
    pub cache: Option<Arc<rune::ImageCache>>,
    remote: Arc<Mutex<HashMap<String, Remote>>>,
    remote_any: std::sync::atomic::AtomicBool,
    waker: Option<rune::Waker>,
    /// The image files in the open notes folder, for `![[name]]` embeds. Made on first use.
    index: std::cell::RefCell<Option<Vec<String>>>,
    /// Handles of the files the preview and the board cards show, by path and file time, with
    /// the `tick` each was last asked for. The cache frees an image when its last handle drops,
    /// so these keep a loading image alive between frames.
    files: std::cell::RefCell<HashMap<(PathBuf, u128), (rune::Image, u64)>>,
    /// Counts the views that asked for files: `poll` advances it after each one, which `asked`
    /// marks.
    tick: std::cell::Cell<u64>,
    asked: std::cell::Cell<bool>,
    /// The size each of those files' headers gives, read when the file is first asked for, so a
    /// picture takes its room before its decode is done.
    heads: std::cell::RefCell<HashMap<rune::ImageId, [u32; 2]>>,
    /// Async thumbnail handles for the Attachments Gallery Tab (320 pt max decode width), keyed
    /// by `(path, modified_ns)` so rendering tiles performs zero `fs::metadata` syscalls.
    thumbs: std::cell::RefCell<HashMap<(PathBuf, u128), rune::Image>>,
    /// How many kept images had loaded at the last poll.
    done: std::cell::Cell<usize>,
    /// Counts what changes the pictures the reader page shows: a load, or the folder's image
    /// files. Part of the page's memo version (`ui::preview`).
    pub epoch: std::cell::Cell<u64>,
    /// The folder the last inserted image came from, this session. Insert image starts there.
    pub came_from: Option<PathBuf>,
}

impl Images {
    pub fn start(&mut self, waker: rune::Waker) {
        self.cache = Some(Arc::new(rune::ImageCache::new(waker.clone())));
        self.waker = Some(waker);
    }

    /// An image file, loaded once and kept while the preview shows it. A file that changed on
    /// disk loads again.
    pub fn file(&self, path: &Path) -> Option<rune::Image> {
        let cache = self.cache.as_ref()?;
        let t = std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
        let now = self.tick.get();
        self.asked.set(true);
        let mut files = self.files.borrow_mut();
        if let Some((image, at)) = files.get_mut(&(path.to_path_buf(), t)) {
            *at = now;
            return Some(image.clone());
        }
        let mut heads = self.heads.borrow_mut();
        if files.len() >= KEEP_FILES {
            // Only what this view and the last one asked for stays. A board of many image cards
            // asks for every one each view, and a handle dropped while it draws would make the
            // next view decode that file again.
            files.retain(|_, (_, at)| *at + 1 >= now);
            heads.retain(|id, _| files.values().any(|(image, _)| image.id() == *id));
        }
        let image = cache.file(path, 1200.0, crate::theme::scale());
        if let Some(size) = header_size(path) {
            heads.insert(image.id(), size);
        }
        files.insert((path.to_path_buf(), t), (image.clone(), now));
        Some(image)
    }

    /// An image's size in pixels: decoded, or while it decodes, what its file's header says.
    pub fn size(&self, image: &rune::Image) -> Option<[u32; 2]> {
        image.size().or_else(|| self.heads.borrow().get(&image.id()).copied()).filter(|[w, h]| *w > 0 && *h > 0)
    }

    /// An attachment thumbnail decoded asynchronously at gallery tile resolution (`320 pt` max),
    /// keyed by `(path, modified_ns)` so grid frames avoid per-tile filesystem metadata calls.
    pub fn thumb(&self, path: &Path, modified_ns: u128) -> Option<rune::Image> {
        let cache = self.cache.as_ref()?;
        let mut thumbs = self.thumbs.borrow_mut();
        if thumbs.len() > 256 {
            thumbs.clear();
        }
        Some(
            thumbs
                .entry((path.to_path_buf(), modified_ns))
                .or_insert_with(|| cache.file(path, 320.0, crate::theme::scale()))
                .clone(),
        )
    }

    /// True when an image loaded since the last call, so the view runs again with its size.
    pub fn poll(&self) -> bool {
        if self.asked.replace(false) {
            self.tick.set(self.tick.get() + 1);
        }
        let local = self.files.borrow().values().filter(|(i, _)| i.is_ready()).count();
        let thumbs = self.thumbs.borrow().values().filter(|i| i.is_ready()).count();
        let remote = if self.remote_any.load(std::sync::atomic::Ordering::Relaxed) {
            self.remote.lock().unwrap_or_else(std::sync::PoisonError::into_inner).values().filter(|r| !matches!(r, Remote::Loading)).count()
        } else {
            0
        };
        let n = local + thumbs + remote;
        let changed = n != self.done.get();
        self.done.set(n);
        if changed {
            self.epoch.set(self.epoch.get() + 1);
        }
        changed
    }

    /// Blocks until every local image and thumbnail requested so far has finished decoding (`M12`).
    pub fn wait_all(&self) {
        let handles: Vec<rune::Image> = {
            let f = self.files.borrow();
            let t = self.thumbs.borrow();
            f.values().map(|(i, _)| i.clone()).chain(t.values().cloned()).collect()
        };
        for img in handles {
            let _ = img.wait();
        }
        let _ = self.poll();
    }

    /// The folder's image files changed: the next embed lookup lists them again.
    pub fn forget_index(&self) {
        *self.index.borrow_mut() = None;
        self.epoch.set(self.epoch.get() + 1);
    }

    /// A web image, downloaded once on another thread. Later calls get it from memory.
    pub fn remote(&self, url: &str) -> Remote {
        let mut map = self.remote.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(r) = map.get(url) {
            return r.clone();
        }
        let Some(cache) = self.cache.clone() else { return Remote::Failed("No image cache.".into()) };
        if map.len() >= 128 {
            map.retain(|_, v| matches!(v, Remote::Loading));
        }
        self.remote_any.store(true, std::sync::atomic::Ordering::Relaxed);
        map.insert(url.to_string(), Remote::Loading);
        let (slot, waker, url2) = (self.remote.clone(), self.waker.clone(), url.to_string());
        let _ = std::thread::Builder::new().name("tarn-image".into()).spawn(move || {
            let got = fetch(&url2).map(|bytes| cache.load(bytes));
            let r = match got {
                Ok(img) => Remote::Ready(img),
                Err(e) => Remote::Failed(e),
            };
            slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(url2, r);
            if let Some(w) = waker {
                w();
            }
        });
        Remote::Loading
    }
}

/// A raster file's size from its header. An SVG gets none: Rune rasterizes it at the size it
/// draws, not at the size its header gives.
fn header_size(path: &Path) -> Option<[u32; 2]> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if ext.eq_ignore_ascii_case("svg") || ext.eq_ignore_ascii_case("svgz") {
        return None;
    }
    crate::attachments::read_attachment_details(path, ext).dimensions.map(|(w, h)| [w, h])
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let agent = ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(10)).timeout(std::time::Duration::from_secs(30)).build();
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    resp.into_reader().take(MAX_BYTES).read_to_end(&mut out).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Every image file under `root`, as paths relative to it. Hidden folders stay out.
pub fn list(root: &Path) -> Vec<String> {
    tarn_core::vault::list_images(root)
}

/// `name` with a number before the extension until no file in `dir` has it.
fn unique(dir: &Path, name: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').map_or((name, ""), |(s, e)| (s, e));
    let mut n = 1;
    loop {
        let cand = match (n, ext.is_empty()) {
            (1, true) => stem.to_string(),
            (1, false) => format!("{stem}.{ext}"),
            (_, true) => format!("{stem} {n}"),
            (_, false) => format!("{stem} {n}.{ext}"),
        };
        if !dir.join(&cand).exists() {
            return cand;
        }
        n += 1;
    }
}

impl App {
    /// Where the pixels of an image in the active note come from.
    pub fn image_source(&self, img: &Img) -> Source {
        self.image_source_in(self.active.as_deref(), img)
    }

    /// Where the pixels of an image in `note_rel` (or vault root if `None`) come from.
    pub fn image_source_in(&self, note_rel: Option<&str>, img: &Img) -> Source {
        let src = img.src.trim();
        if src.starts_with("http://") || src.starts_with("https://") {
            return Source::Url(src.to_string());
        }
        let Some(v) = &self.vault else { return Source::Missing(src.to_string()) };
        let dir = note_rel.map_or("", md::dir);
        if img.embed {
            let mut idx = self.images.index.borrow_mut();
            let all = idx.get_or_insert_with(|| list(&v.path));
            let want = src.to_lowercase();
            let name = want.rsplit('/').next().unwrap_or(&want).to_string();
            // The exact path first, then the same name in the note's folder, then anywhere.
            let hit = all
                .iter()
                .find(|p| p.to_lowercase() == want)
                .or_else(|| all.iter().find(|p| md::dir(p) == dir && p.to_lowercase().ends_with(&name)))
                .or_else(|| all.iter().find(|p| p.rsplit('/').next().is_some_and(|n| n.to_lowercase() == name)));
            return hit.map_or_else(|| Source::Missing(src.to_string()), |p| Source::File(v.path.join(p)));
        }
        if let Some(p) = src.strip_prefix("file://") {
            return Source::File(PathBuf::from(p));
        }
        if Path::new(src).is_absolute() {
            return Source::File(PathBuf::from(src));
        }
        // Relative to the note, as Markdown means it, then relative to the notes folder.
        for base in [dir, ""] {
            if let Some(rel) = md::resolve(base, src) {
                let p = v.path.join(&rel);
                if p.is_file() {
                    return Source::File(p);
                }
            }
        }
        Source::Missing(src.to_string())
    }

    /// Links image files at the caret of the active note. Files from outside the notes folder
    /// are copied into `Attachments/` first. False when none of the files is an image.
    pub fn insert_images(&mut self, paths: &[PathBuf], tx: &mut Tx) -> bool {
        let Some(root) = self.vault.as_ref().map(|v| v.path.clone()) else { return false };
        if !self.has_active_note() {
            self.notice = Some("Open a note first, then add the image to it.".into());
            return false;
        }
        if self.active.as_deref().is_some_and(|a| self.note_locked(a)) {
            self.notice = Some("Unlock the note first, then add the image to it.".into());
            return false;
        }
        let images: Vec<&PathBuf> = paths.iter().filter(|p| md::is_image(&p.to_string_lossy())).collect();
        if images.is_empty() {
            if !paths.is_empty() {
                self.notice = Some("Only images can go into a note: PNG, JPEG, GIF, WebP, BMP, SVG or AVIF.".into());
            }
            return false;
        }
        // Nothing is copied for a place on the map that takes no image (unless editing in a sheet).
        if !self.sheet_editing() && self.mode == crate::app::Mode::Map && self.map_image_place(tx).is_none() {
            return false;
        }
        self.images.came_from = images.last().and_then(|p| p.parent()).map(Path::to_path_buf);
        let mut rels = Vec::new();
        for p in images {
            let inside = p.canonicalize().ok().zip(root.canonicalize().ok()).and_then(|(p, r)| p.strip_prefix(&r).ok().map(Path::to_path_buf));
            let rel = match inside {
                Some(r) if !r.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')) => r.to_string_lossy().replace('\\', "/"),
                _ => {
                    if std::fs::metadata(p).map_or(0, |m| m.len()) > MAX_BYTES {
                        self.notice = Some(format!("{} is larger than 50 MB, so Tarn did not add it.", p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())));
                        continue;
                    }
                    let dir = root.join(ATTACHMENTS);
                    let name = p.file_name().map_or_else(|| "image.png".to_string(), |n| n.to_string_lossy().into_owned());
                    let name = unique(&dir, &name);
                    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(p, dir.join(&name))) {
                        self.notice = Some(format!("Could not copy {name}: {e}"));
                        continue;
                    }
                    self.ensure_attachments_folder_listed();
                    format!("{ATTACHMENTS}/{name}")
                }
            };
            rels.push(rel);
        }
        self.link_images(&rels, tx)
    }

    /// Saves raw bytes into `Attachments/<unique name>` and refreshes the attachments folder list.
    pub fn save_attachment_bytes(&mut self, base_name: &str, bytes: &[u8]) -> Option<String> {
        let root = self.vault.as_ref().map(|v| v.path.clone())?;
        let dir = root.join(ATTACHMENTS);
        let name = unique(&dir, base_name);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| crate::vault::write_atomic(&dir.join(&name), bytes)) {
            self.notice = Some(format!("Could not save the image: {e}"));
            return None;
        }
        self.ensure_attachments_folder_listed();
        self.images.forget_index();
        Some(format!("{ATTACHMENTS}/{name}"))
    }

    /// Saves pasted PNG bytes into `Attachments/` and links them at the caret.
    pub fn paste_image(&mut self, png: &[u8], tx: &mut Tx) -> bool {
        let Some(root) = self.vault.as_ref().map(|v| v.path.clone()) else { return false };
        if !self.has_active_note() {
            return false;
        }
        if self.active.as_deref().is_some_and(|a| self.note_locked(a)) {
            self.notice = Some("Unlock the note first, then add the image to it.".into());
            return false;
        }
        if !self.sheet_editing() && self.mode == crate::app::Mode::Map && self.map_image_place(tx).is_none() {
            return false;
        }
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        let t = rune::LocalTime::at(ms);
        let name = format!("Pasted image {:04}-{:02}-{:02} {:02}.{:02}.{:02}.png", t.year, t.month, t.day, t.hour, t.minute, t.second);
        let dir = root.join(ATTACHMENTS);
        let name = unique(&dir, &name);
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|_| crate::vault::write_atomic(&dir.join(&name), png)) {
            self.notice = Some(format!("Could not save the pasted image: {e}"));
            return false;
        }
        self.ensure_attachments_folder_listed();
        self.link_images(&[format!("{ATTACHMENTS}/{name}")], tx)
    }

    /// A paste into the editor: image files and a copied image become links; pasting a URL over a
    /// non-empty single-line selection wraps it as `[selection](url)`; pasting formatted HTML/Word
    /// clipboard content converts it to clean Markdown via `html5ever` (`P-MD-05`). Other pastes
    /// go to the field as plain text.
    pub fn paste_content(&mut self, content: &rune::ClipboardContent, tx: &mut Tx) -> bool {
        if content.files().iter().any(|f| md::is_image(&f.to_string_lossy())) {
            return self.insert_images(content.files(), tx);
        }
        match content.image() {
            Some(img) if content.text().trim().is_empty() => return self.paste_image(img.png(), tx),
            _ => {}
        }
        if self.writing() {
            let pasted = content.text();
            let wrapped = {
                let e = self.target_edit();
                smart_url_paste(&e.text, e.anchor, e.focus, pasted).map(|(w, end)| (e.anchor.min(e.focus), e.anchor.max(e.focus), w, end))
            };
            if let Some((lo, hi, w, end)) = wrapped {
                let e = self.target_edit();
                e.undo_group(|e| {
                    e.set_selection(lo, hi);
                    e.insert(&w);
                    e.set_selection(end, end);
                });
                self.target_changed(tx);
                return true;
            }
            if let Some(html) = content.html()
                && let Some(markdown) = html_to_markdown(html)
            {
                let e = self.target_edit();
                e.paste(&markdown);
                self.target_changed(tx);
                return true;
            }
        }
        false
    }

    /// Reads the clipboard asynchronously and pastes its plain-text flavor verbatim, bypassing
    /// HTML-to-Markdown conversion (`Ctrl+Shift+V` / `Paste as plain text`, `P-MD-05`).
    pub fn paste_plain(&mut self, tx: &mut Tx) {
        if !self.writing() {
            return;
        }
        tx.read_clipboard(|s: &mut App, content, tx| {
            s.paste_plain_content(content, tx);
        });
    }

    /// Inserts `content.text()` verbatim into the active editor when writing.
    pub fn paste_plain_content(&mut self, content: &rune::ClipboardContent, tx: &mut Tx) -> bool {
        if !self.writing() || content.text().is_empty() {
            return false;
        }
        let e = self.target_edit();
        e.paste(content.text());
        self.target_changed(tx);
        true
    }

    /// Asks for an image file, then links it in the active note. The chooser starts in the
    /// folder the last inserted image came from, else in the note's own folder.
    pub fn pick_image(&mut self, tx: &mut Tx) {
        if !self.has_active_note() {
            return;
        }
        let note_dir = self.vault.as_ref().zip(self.active.as_deref()).map(|(v, a)| v.path.join(md::dir(a)));
        let directory = self.images.came_from.clone().filter(|d| d.is_dir()).or(note_dir).unwrap_or_else(crate::store::documents_dir);
        let options = FileDialogOptions { title: "Insert an image".into(), directory: Some(directory), ..Default::default() }.filter("Images", &md::IMAGE_EXT);
        tx.open_file(options, |s: &mut App, result, tx| match result {
            Ok(Some(path)) => {
                s.insert_images(&[path], tx);
            }
            Ok(None) => {}
            Err(e) => s.notice = Some(format!("Could not show the file picker: {e}")),
        });
    }

    /// Writes `![name](path)` lines at the caret of the active editor (edit sheet or Source),
    /// into the selected card/column on the Board, or as a new node on the Map (MAP-048).
    fn link_images(&mut self, rels: &[String], tx: &mut Tx) -> bool {
        if rels.is_empty() {
            return false;
        }
        let dir = self.active.as_deref().map_or("", md::dir).to_string();
        let lines: Vec<String> = rels
            .iter()
            .map(|r| {
                let file = r.rsplit('/').next().unwrap_or(r);
                let alt = file.rsplit_once('.').map_or(file, |(b, _)| b);
                format!("![{}]({})", alt.replace(['[', ']'], ""), md::link_path(&md::relative(&dir, r)))
            })
            .collect();
        if self.sheet_editing() {
            let card_mode = self.sheet().and_then(|sh| sh.card).is_some_and(|cv| {
                if cv.new_in_column.is_some() {
                    return true;
                }
                let t = self.map_tree();
                t.find(cv.node).is_some_and(|i| crate::board::is_task(&t, i))
            });
            let e = self.target_edit();
            let s = format_image_paste(&e.text, e.anchor, e.focus, &lines, card_mode, true);
            e.paste(&s);
            self.images.forget_index();
            self.target_changed(tx);
            return true;
        }
        if self.mode == crate::app::Mode::Map {
            self.images.forget_index();
            return self.map_insert_images(&lines, tx);
        }
        if self.mode == crate::app::Mode::Board {
            self.images.forget_index();
            return self.board_insert_images(&lines, tx);
        }
        let in_source = self.mode == crate::app::Mode::Source;
        let e = self.cur_edit();
        if !in_source && let Some(fm) = crate::front_matter::split(&e.text) {
            let body_start = crate::sheet::line_bytes(&e.text, &(fm.end..fm.end)).start;
            if e.anchor.min(e.focus) < body_start {
                e.set_selection(body_start, body_start);
            }
        }
        let s = format_image_paste(&e.text, e.anchor, e.focus, &lines, false, false);
        e.paste(&s);
        self.after_edit();
        self.images.forget_index();
        if in_source {
            self.focus_editor(tx);
        }
        true
    }
}

/// Formats `lines` (`![alt](path)`) for pasting at `(anchor, focus)` inside `text`, preserving
/// indentation and keeping images inside a Kanban task card's body when `card_mode` is true.
pub(crate) fn format_image_paste(text: &str, anchor: usize, focus: usize, lines: &[String], card_mode: bool, in_sheet: bool) -> String {
    let lo = anchor.min(focus).min(text.len());
    let hi = anchor.max(focus).min(text.len());
    let before = text[..lo].chars().last();
    let after = text[hi..].chars().next();
    let line_start = text[..lo].rfind('\n').map_or(0, |i| i + 1);
    let line_prefix = &text[line_start..lo];
    let line_indent = &line_prefix[..line_prefix.len() - line_prefix.trim_start_matches([' ', '\t']).len()];
    let on_ws_only_prefix = !line_prefix.is_empty() && line_prefix.len() == line_indent.len();

    let card_body_indent = card_mode.then(|| {
        let first_line = text.split('\n').next().unwrap_or("");
        let item_indent = &first_line[..first_line.len() - first_line.trim_start_matches([' ', '\t']).len()];
        format!("{item_indent}  ")
    });

    let mut s = String::new();
    if let Some(ref min_indent) = card_body_indent {
        if line_start == 0 && !line_prefix.trim().is_empty() {
            s.push_str("\n\n");
            s.push_str(min_indent);
            s.push_str(&lines.join(&format!("\n{min_indent}")));
            if after.is_some_and(|c| c != '\n') {
                s.push('\n');
            }
            return s;
        }
        if line_prefix.is_empty() {
            s.push_str(min_indent);
            s.push_str(&lines.join(&format!("\n{min_indent}")));
            if after.is_some_and(|c| c != '\n') {
                s.push('\n');
            }
            return s;
        }
        if on_ws_only_prefix {
            let eff = if line_indent.len() >= min_indent.len() { line_indent } else { min_indent.as_str() };
            if line_indent.len() < min_indent.len() {
                s.push_str(&min_indent[line_indent.len()..]);
            }
            s.push_str(&lines.join(&format!("\n{eff}")));
            if after.is_some_and(|c| c != '\n') {
                s.push('\n');
            }
            return s;
        }
        let eff = if line_indent.len() >= min_indent.len() { line_indent } else { min_indent.as_str() };
        if before.is_some_and(|c| c != '\n') {
            s.push('\n');
        }
        s.push_str(eff);
        s.push_str(&lines.join(&format!("\n{eff}")));
        if after.is_some_and(|c| c != '\n') {
            s.push('\n');
        }
        return s;
    }

    if on_ws_only_prefix {
        s.push_str(&lines.join(&format!("\n{line_indent}")));
    } else {
        if before.is_some_and(|c| c != '\n') {
            s.push('\n');
        }
        if !line_indent.is_empty() {
            s.push_str(line_indent);
            s.push_str(&lines.join(&format!("\n{line_indent}")));
        } else {
            s.push_str(&lines.join("\n"));
        }
    }
    if in_sheet {
        if after.is_some_and(|c| c != '\n') {
            s.push('\n');
        }
    } else if after.is_none_or(|c| c != '\n') {
        s.push('\n');
    }
    s
}

/// True when `s` is a single-token `http://` or `https://` URL.
pub fn is_http_url(s: &str) -> bool {
    let t = s.trim();
    (t.starts_with("http://") || t.starts_with("https://")) && !t.contains(char::is_whitespace) && t.len() > 8
}

/// When pasting an `http://` / `https://` URL over a non-empty single-line text selection, wraps
/// the selection as `[selected](url)` instead of overwriting the label.
pub fn smart_url_paste(text: &str, a: usize, b: usize, pasted: &str) -> Option<(String, usize)> {
    let url = pasted.trim();
    if !is_http_url(url) {
        return None;
    }
    let (lo, hi) = (a.min(b).min(text.len()), a.max(b).min(text.len()));
    if lo >= hi || !text.is_char_boundary(lo) || !text.is_char_boundary(hi) {
        return None;
    }
    let sel = &text[lo..hi];
    if sel.contains('\n') || sel.trim().is_empty() || is_http_url(sel) {
        return None;
    }
    let wrapped = format!("[{sel}]({url})");
    let end = lo + wrapped.len();
    Some((wrapped, end))
}

// ---------- HTML / Word-to-Markdown paste (`P-MD-05`) ----------

/// Converts clipboard HTML (web pages, Microsoft Word, Google Docs, Notion, GitHub) into clean
/// Markdown via `html5ever` + `markup5ever_rcdom`. Returns `None` when the HTML carries no
/// semantic formatting (so plain-text clipboard content pastes untouched).
pub fn html_to_markdown(raw_html: &str) -> Option<String> {
    use html5ever::tendril::TendrilSink as _;
    use markup5ever_rcdom::RcDom;

    let cleaned = preprocess_clipboard_html(raw_html);
    if cleaned.trim().is_empty() {
        return None;
    }
    let dom = html5ever::parse_document(RcDom::default(), Default::default())
        .from_utf8()
        .read_from(&mut cleaned.as_bytes())
        .ok()?;

    let mut stats = HtmlStats::default();
    scan_formatting(&dom.document, &mut stats);
    if !stats.has_formatting() {
        return None;
    }

    let mut blocks = Vec::new();
    render_block_children(&dom.document, &mut blocks);
    let md = join_markdown_blocks(&blocks);
    (!md.trim().is_empty()).then_some(md)
}

/// Strips Windows `CF_HTML` headers, extracts `<!--StartFragment-->...<!--EndFragment-->` when
/// present, drops Word conditional metadata blocks (`<!--[if ...]>...<![endif]-->`), and removes
/// XML processing instructions (`<?xml ...?>`).
fn preprocess_clipboard_html(raw: &str) -> String {
    let mut s = raw;
    // Strip Windows CF_HTML header lines before the first `<`.
    if s.starts_with("Version:")
        && let Some(idx) = s.find('<')
    {
        s = &s[idx..];
    }
    // Extract between StartFragment and EndFragment markers when both are present.
    let low = s.to_ascii_lowercase();
    if let Some(sf) = low.find("<!--startfragment-->") {
        let start = sf + "<!--startfragment-->".len();
        if let Some(ef_rel) = low[start..].find("<!--endfragment-->") {
            s = &s[start..start + ef_rel];
        }
    }

    // Strip `<?xml ...?>`, `<!--[if ...]>...<![endif]-->`, and `<![if ...]>` / `<![endif]>`.
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while !rest.is_empty() {
        let bytes = rest.as_bytes();
        if bytes.starts_with(b"<?")
            && let Some(end) = rest.find("?>")
        {
            rest = &rest[end + 2..];
            continue;
        }
        if bytes.get(..7).is_some_and(|b| b.eq_ignore_ascii_case(b"<!--[if")) {
            let low_r = rest.to_ascii_lowercase();
            if let Some(end) = low_r.find("<![endif]-->") {
                rest = &rest[end + "<![endif]-->".len()..];
                continue;
            }
            if let Some(end) = rest.find("-->") {
                rest = &rest[end + 3..];
                continue;
            }
        }
        if bytes.get(..5).is_some_and(|b| b.eq_ignore_ascii_case(b"<![if"))
            && let Some(end) = rest.find('>')
        {
            rest = &rest[end + 1..];
            continue;
        }
        if bytes.get(..9).is_some_and(|b| b.eq_ignore_ascii_case(b"<![endif]"))
            && let Some(end) = rest.find('>')
        {
            rest = &rest[end + 1..];
            continue;
        }
        let ch = rest.chars().next().unwrap();
        out.push(ch);
        rest = &rest[ch.len_utf8()..];
    }
    out
}

#[derive(Default)]
struct HtmlStats {
    semantic: bool,
    paragraphs: usize,
}

impl HtmlStats {
    fn has_formatting(&self) -> bool {
        self.semantic || self.paragraphs >= 2
    }
}

fn attr_val(attrs: &[html5ever::Attribute], name: &str) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.name.local.as_ref().eq_ignore_ascii_case(name))
        .map(|a| a.value.to_string())
}

fn has_attr(attrs: &[html5ever::Attribute], name: &str) -> bool {
    attrs.iter().any(|a| a.name.local.as_ref().eq_ignore_ascii_case(name))
}

fn style_prop(style: &str, prop: &str) -> Option<String> {
    for decl in style.split(';') {
        if let Some((k, v)) = decl.split_once(':')
            && k.trim().eq_ignore_ascii_case(prop)
        {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn is_hidden_element(attrs: &[html5ever::Attribute]) -> bool {
    if has_attr(attrs, "hidden") {
        return true;
    }
    if let Some(style) = attr_val(attrs, "style") {
        if style_prop(&style, "display").is_some_and(|v| v.eq_ignore_ascii_case("none")) {
            return true;
        }
        if style_prop(&style, "mso-hide").is_some_and(|v| v.eq_ignore_ascii_case("all")) {
            return true;
        }
        if style_prop(&style, "mso-list").is_some_and(|v| v.eq_ignore_ascii_case("ignore")) {
            return true;
        }
    }
    false
}

fn is_skipped_tag(tag: &str) -> bool {
    matches!(
        tag,
        "head" | "style" | "script" | "noscript" | "meta" | "link" | "title" | "template" | "iframe" | "object" | "svg"
    )
}

/// Google Docs wraps copied fragments in `<b id="docs-internal-guid-..." style="font-weight:normal;">`.
fn is_non_bold_wrapper(tag: &str, attrs: &[html5ever::Attribute]) -> bool {
    if tag != "b" {
        return false;
    }
    if attr_val(attrs, "id").is_some_and(|id| id.starts_with("docs-internal-guid-")) {
        return true;
    }
    if let Some(style) = attr_val(attrs, "style")
        && let Some(fw) = style_prop(&style, "font-weight")
    {
        let fw = fw.to_ascii_lowercase();
        if fw == "normal" || fw == "400" || fw == "300" {
            return true;
        }
    }
    false
}

fn word_heading_level(attrs: &[html5ever::Attribute]) -> Option<usize> {
    let cls = attr_val(attrs, "class")?;
    for token in cls.split_whitespace() {
        let low = token.to_ascii_lowercase();
        if low == "msotitle" {
            return Some(1);
        }
        if low == "msosubtitle" {
            return Some(2);
        }
        if let Some(rest) = low.strip_prefix("msoheading")
            && let Ok(n) = rest.parse::<usize>()
            && (1..=6).contains(&n)
        {
            return Some(n);
        }
    }
    None
}

/// Parses Word `mso-list:l0 level2 lfo1` into a 0-based nesting depth when this `<p>` is a Word list item.
fn word_list_depth(attrs: &[html5ever::Attribute]) -> Option<usize> {
    let style = attr_val(attrs, "style").unwrap_or_default();
    let cls = attr_val(attrs, "class").unwrap_or_default().to_ascii_lowercase();
    if let Some(ml) = style_prop(&style, "mso-list") {
        if ml.eq_ignore_ascii_case("ignore") {
            return None;
        }
        let level = ml
            .split_whitespace()
            .find_map(|tok| tok.to_ascii_lowercase().strip_prefix("level").and_then(|n| n.parse::<usize>().ok()))
            .unwrap_or(1);
        return Some(level.saturating_sub(1));
    }
    if cls.contains("msolistparagraph") {
        return Some(0);
    }
    None
}

fn span_styles(attrs: &[html5ever::Attribute]) -> (bool, bool, bool, bool, bool) {
    let Some(style) = attr_val(attrs, "style") else {
        return (false, false, false, false, false);
    };
    let bold = style_prop(&style, "font-weight").is_some_and(|v| {
        let low = v.to_ascii_lowercase();
        low == "bold" || low == "bolder" || low.parse::<u32>().is_ok_and(|n| n >= 600)
    });
    let italic = style_prop(&style, "font-style").is_some_and(|v| {
        let low = v.to_ascii_lowercase();
        low == "italic" || low == "oblique"
    });
    let strike = style_prop(&style, "text-decoration")
        .or_else(|| style_prop(&style, "text-decoration-line"))
        .is_some_and(|v| v.to_ascii_lowercase().contains("line-through"));
    let mark = style_prop(&style, "background-color")
        .or_else(|| style_prop(&style, "background"))
        .is_some_and(|v| {
            let low = v.to_ascii_lowercase().replace(' ', "");
            low == "yellow"
                || low == "#ffff00"
                || low == "#ff0"
                || low == "rgb(255,255,0)"
                || low == "#fff59d"
                || low == "#fef08a"
        });
    let mono = style_prop(&style, "font-family").is_some_and(|v| {
        let low = v.to_ascii_lowercase();
        low.contains("monospace") || low.contains("courier") || low.contains("consolas") || low.contains("jetbrains") || low.contains("menlo")
    });
    (bold, italic, strike, mark, mono)
}

fn scan_formatting(node: &markup5ever_rcdom::Handle, stats: &mut HtmlStats) {
    use markup5ever_rcdom::NodeData;
    if let NodeData::Element { name, attrs, .. } = &node.data {
        let tag = name.local.as_ref().to_ascii_lowercase();
        let attrs = attrs.borrow();
        if is_skipped_tag(&tag) || is_hidden_element(&attrs) {
            return;
        }
        match tag.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "strong" | "em" | "i" | "del" | "s" | "strike" | "mark" | "code" | "kbd" | "samp"
            | "tt" | "pre" | "ul" | "ol" | "blockquote" | "table" | "hr" | "math" => {
                stats.semantic = true;
            }
            "b" if !is_non_bold_wrapper(&tag, &attrs) => {
                stats.semantic = true;
            }
            "a" if attr_val(&attrs, "href").is_some_and(|h| !h.trim().is_empty() && is_safe_paste_href(&h)) => {
                stats.semantic = true;
            }
            "img" if attr_val(&attrs, "src").is_some_and(|s| !s.trim().is_empty()) => {
                stats.semantic = true;
            }
            "p" => {
                stats.paragraphs += 1;
                if word_heading_level(&attrs).is_some() || word_list_depth(&attrs).is_some() {
                    stats.semantic = true;
                }
            }
            "span" => {
                let (b, i, s, m, _) = span_styles(&attrs);
                if b || i || s || m {
                    stats.semantic = true;
                }
            }
            _ => {}
        }
    }
    for child in node.children.borrow().iter() {
        scan_formatting(child, stats);
    }
}

fn is_block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "html"
            | "body"
            | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "aside"
            | "nav"
            | "figure"
            | "figcaption"
            | "p"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "table"
            | "hr"
            | "dl"
            | "dt"
            | "dd"
    )
}

fn has_block_child(node: &markup5ever_rcdom::Handle) -> bool {
    use markup5ever_rcdom::NodeData;
    for child in node.children.borrow().iter() {
        if let NodeData::Element { name, attrs, .. } = &child.data {
            let tag = name.local.as_ref().to_ascii_lowercase();
            let attrs = attrs.borrow();
            if is_skipped_tag(&tag) || is_hidden_element(&attrs) {
                continue;
            }
            if is_block_tag(&tag) || (tag == "math" && attr_val(&attrs, "display").is_some_and(|d| d.eq_ignore_ascii_case("block"))) {
                return true;
            }
            if is_non_bold_wrapper(&tag, &attrs) && has_block_child(child) {
                return true;
            }
        }
    }
    false
}

fn render_block_children(node: &markup5ever_rcdom::Handle, blocks: &mut Vec<String>) {
    use markup5ever_rcdom::NodeData;
    let mut inline_buf = String::new();
    let flush_inline = |buf: &mut String, blocks: &mut Vec<String>| {
        let trimmed = collapse_inline_paragraph(buf);
        buf.clear();
        if !trimmed.is_empty() {
            blocks.push(trimmed);
        }
    };

    for child in node.children.borrow().iter() {
        match &child.data {
            NodeData::Text { contents } => {
                let s = contents.borrow();
                push_collapsed_ws(&mut inline_buf, &s);
            }
            NodeData::Element { name, attrs, .. } => {
                let tag = name.local.as_ref().to_ascii_lowercase();
                let attrs_ref = attrs.borrow();
                if is_skipped_tag(&tag) || is_hidden_element(&attrs_ref) {
                    continue;
                }
                if is_non_bold_wrapper(&tag, &attrs_ref) && has_block_child(child) {
                    flush_inline(&mut inline_buf, blocks);
                    render_block_children(child, blocks);
                    continue;
                }
                if tag == "math" && attr_val(&attrs_ref, "display").is_some_and(|d| d.eq_ignore_ascii_case("block")) {
                    flush_inline(&mut inline_buf, blocks);
                    if let Some(tex) = extract_math_annotation(child) {
                        blocks.push(format!("$$\n{}\n$$", tex.trim()));
                    } else {
                        let txt = collect_plain_text(child);
                        if !txt.trim().is_empty() {
                            blocks.push(txt.trim().to_string());
                        }
                    }
                    continue;
                }
                if is_block_tag(&tag) {
                    flush_inline(&mut inline_buf, blocks);
                    render_block_element(&tag, &attrs_ref, child, blocks);
                } else {
                    render_inline(child, &mut inline_buf, false);
                }
            }
            _ => {}
        }
    }
    flush_inline(&mut inline_buf, blocks);
}

fn render_block_element(tag: &str, attrs: &[html5ever::Attribute], node: &markup5ever_rcdom::Handle, blocks: &mut Vec<String>) {
    match tag {
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = tag[1..].parse::<usize>().unwrap_or(1);
            let text = render_inline_children(node, false);
            let single = collapse_single_line(&text);
            if !single.is_empty() {
                blocks.push(format!("{} {single}", "#".repeat(level)));
            }
        }
        "p" => {
            if let Some(level) = word_heading_level(attrs) {
                let text = collapse_single_line(&render_inline_children(node, false));
                if !text.is_empty() {
                    blocks.push(format!("{} {text}", "#".repeat(level)));
                }
                return;
            }
            if let Some(depth) = word_list_depth(attrs) {
                let text = collapse_inline_paragraph(&render_inline_children(node, false));
                let stripped = strip_word_bullet_prefix(&text);
                if !stripped.is_empty() {
                    let indent = "  ".repeat(depth);
                    let line = format!("{indent}- {stripped}");
                    // Merge adjacent Word list paragraphs into one tight list block.
                    if let Some(last) = blocks.last_mut()
                        && last.lines().all(|l| l.trim_start().starts_with("- "))
                    {
                        last.push('\n');
                        last.push_str(&line);
                    } else {
                        blocks.push(line);
                    }
                }
                return;
            }
            let text = collapse_inline_paragraph(&render_inline_children(node, false));
            if !text.is_empty() {
                blocks.push(text);
            }
        }
        "hr" => blocks.push("---".into()),
        "pre" => {
            if let Some(code_md) = render_pre_block(node, attrs) {
                blocks.push(code_md);
            }
        }
        "blockquote" => {
            let mut inner = Vec::new();
            render_block_children(node, &mut inner);
            let joined = join_markdown_blocks(&inner);
            if !joined.is_empty() {
                let quoted = joined
                    .lines()
                    .map(|l| if l.trim().is_empty() { ">".to_string() } else { format!("> {l}") })
                    .collect::<Vec<_>>()
                    .join("\n");
                blocks.push(quoted);
            }
        }
        "ul" | "ol" => {
            let ordered = tag == "ol";
            let start = attr_val(attrs, "start").and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(1);
            let rendered = render_list_node(node, ordered, start, 0);
            if !rendered.is_empty() {
                blocks.push(rendered);
            }
        }
        "table" => {
            if let Some(tbl) = render_table_node(node) {
                blocks.push(tbl);
            }
        }
        "html" | "body" | "div" | "section" | "article" | "main" | "header" | "footer" | "aside" | "nav" | "figure" | "figcaption" | "dl"
        | "dt" | "dd" => {
            if has_block_child(node) {
                render_block_children(node, blocks);
            } else {
                let text = collapse_inline_paragraph(&render_inline_children(node, false));
                if !text.is_empty() {
                    blocks.push(text);
                }
            }
        }
        _ => render_block_children(node, blocks),
    }
}

fn render_pre_block(node: &markup5ever_rcdom::Handle, pre_attrs: &[html5ever::Attribute]) -> Option<String> {
    use markup5ever_rcdom::NodeData;
    let mut lang = detect_code_lang(pre_attrs);
    let mut raw = String::new();
    for child in node.children.borrow().iter() {
        if let NodeData::Element { name, attrs, .. } = &child.data {
            let t = name.local.as_ref().to_ascii_lowercase();
            let attrs_ref = attrs.borrow();
            if t == "code" {
                if lang.is_empty() {
                    lang = detect_code_lang(&attrs_ref);
                }
                collect_raw_pre_text(child, &mut raw);
                continue;
            }
        }
        collect_raw_pre_text(child, &mut raw);
    }
    let body = raw.replace("\r\n", "\n").replace('\r', "\n");
    let body = body.trim_end_matches('\n');
    if body.is_empty() {
        return None;
    }
    let mut fence_len = 3usize;
    while body.contains(&"`".repeat(fence_len)) {
        fence_len += 1;
    }
    let fence = "`".repeat(fence_len);
    Some(format!("{fence}{lang}\n{body}\n{fence}"))
}

fn detect_code_lang(attrs: &[html5ever::Attribute]) -> String {
    for key in ["data-lang", "data-language"] {
        if let Some(v) = attr_val(attrs, key) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    if let Some(cls) = attr_val(attrs, "class") {
        for tok in cls.split_whitespace() {
            for prefix in ["language-", "lang-", "brush:"] {
                if let Some(rest) = tok.strip_prefix(prefix)
                    && !rest.is_empty()
                {
                    return rest.to_string();
                }
            }
        }
    }
    String::new()
}

fn collect_raw_pre_text(node: &markup5ever_rcdom::Handle, out: &mut String) {
    use markup5ever_rcdom::NodeData;
    match &node.data {
        NodeData::Text { contents } => out.push_str(&contents.borrow()),
        NodeData::Element { name, attrs, .. } => {
            let t = name.local.as_ref().to_ascii_lowercase();
            let attrs = attrs.borrow();
            if is_skipped_tag(&t) || is_hidden_element(&attrs) {
                return;
            }
            if t == "br" {
                out.push('\n');
                return;
            }
            for ch in node.children.borrow().iter() {
                collect_raw_pre_text(ch, out);
            }
        }
        _ => {}
    }
}

fn render_list_node(node: &markup5ever_rcdom::Handle, ordered: bool, start: u64, depth: usize) -> String {
    use markup5ever_rcdom::NodeData;
    let indent = "  ".repeat(depth);
    let mut lines = Vec::new();
    let mut num = start;
    for child in node.children.borrow().iter() {
        if let NodeData::Element { name, attrs, .. } = &child.data {
            let tag = name.local.as_ref().to_ascii_lowercase();
            let attrs = attrs.borrow();
            if is_skipped_tag(&tag) || is_hidden_element(&attrs) {
                continue;
            }
            if tag == "li" {
                let task = detect_list_item_checkbox(child);
                let marker = if let Some(checked) = task {
                    if checked { "- [x] ".to_string() } else { "- [ ] ".to_string() }
                } else if ordered {
                    let m = format!("{num}. ");
                    num += 1;
                    m
                } else {
                    "- ".to_string()
                };
                render_list_item(child, &indent, &marker, depth, &mut lines);
            } else if tag == "ul" || tag == "ol" {
                let sub = render_list_node(child, tag == "ol", 1, depth + 1);
                if !sub.is_empty() {
                    lines.push(sub);
                }
            }
        }
    }
    lines.join("\n")
}

fn detect_list_item_checkbox(li: &markup5ever_rcdom::Handle) -> Option<bool> {
    use markup5ever_rcdom::NodeData;
    fn check(node: &markup5ever_rcdom::Handle, depth: usize) -> Option<bool> {
        if depth > 2 {
            return None;
        }
        for ch in node.children.borrow().iter() {
            match &ch.data {
                NodeData::Text { contents } if contents.borrow().trim().is_empty() => continue,
                NodeData::Element { name, attrs, .. } => {
                    let t = name.local.as_ref().to_ascii_lowercase();
                    let attrs = attrs.borrow();
                    if t == "input" && attr_val(&attrs, "type").is_some_and(|v| v.eq_ignore_ascii_case("checkbox")) {
                        return Some(has_attr(&attrs, "checked"));
                    }
                    if matches!(t.as_str(), "p" | "label" | "span" | "div") {
                        return check(ch, depth + 1);
                    }
                    return None;
                }
                _ => return None,
            }
        }
        None
    }
    check(li, 0)
}

fn render_list_item(li: &markup5ever_rcdom::Handle, indent: &str, marker: &str, depth: usize, lines: &mut Vec<String>) {
    use markup5ever_rcdom::NodeData;
    let mut first_inline = String::new();
    let mut sub_blocks: Vec<String> = Vec::new();
    let mut sub_lists: Vec<String> = Vec::new();

    for ch in li.children.borrow().iter() {
        match &ch.data {
            NodeData::Text { contents } => push_collapsed_ws(&mut first_inline, &contents.borrow()),
            NodeData::Element { name, attrs, .. } => {
                let tag = name.local.as_ref().to_ascii_lowercase();
                let attrs_ref = attrs.borrow();
                if is_skipped_tag(&tag) || is_hidden_element(&attrs_ref) {
                    continue;
                }
                if tag == "ul" || tag == "ol" {
                    let start = attr_val(&attrs_ref, "start").and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(1);
                    let sub = render_list_node(ch, tag == "ol", start, depth + 1);
                    if !sub.is_empty() {
                        sub_lists.push(sub);
                    }
                } else if is_block_tag(&tag) {
                    let mut inner = Vec::new();
                    render_block_element(&tag, &attrs_ref, ch, &mut inner);
                    sub_blocks.extend(inner);
                } else {
                    render_inline(ch, &mut first_inline, false);
                }
            }
            _ => {}
        }
    }

    let head = collapse_inline_paragraph(&first_inline);
    let cont_indent = format!("{indent}{}", " ".repeat(marker.len()));
    let mut wrote_first = false;
    if !head.is_empty() {
        let mut iter = head.lines();
        if let Some(first) = iter.next() {
            lines.push(format!("{indent}{marker}{first}"));
            wrote_first = true;
        }
        for rest in iter {
            lines.push(format!("{cont_indent}{rest}"));
        }
    }
    for blk in sub_blocks {
        if !wrote_first {
            let mut iter = blk.lines();
            if let Some(first) = iter.next() {
                lines.push(format!("{indent}{marker}{first}"));
                wrote_first = true;
            }
            for rest in iter {
                lines.push(format!("{cont_indent}{rest}"));
            }
        } else {
            for rest in blk.lines() {
                lines.push(format!("{cont_indent}{rest}"));
            }
        }
    }
    if !wrote_first && !sub_lists.is_empty() {
        lines.push(format!("{indent}{}", marker.trim_end()));
    }
    for sub in sub_lists {
        lines.push(sub);
    }
}

fn render_table_node(table: &markup5ever_rcdom::Handle) -> Option<String> {
    use markup5ever_rcdom::NodeData;
    struct Row {
        is_head: bool,
        cells: Vec<(String, &'static str)>,
    }

    fn collect_rows(node: &markup5ever_rcdom::Handle, in_thead: bool, rows: &mut Vec<Row>) {
        for ch in node.children.borrow().iter() {
            if let NodeData::Element { name, attrs, .. } = &ch.data {
                let tag = name.local.as_ref().to_ascii_lowercase();
                let attrs = attrs.borrow();
                if is_skipped_tag(&tag) || is_hidden_element(&attrs) {
                    continue;
                }
                match tag.as_str() {
                    "thead" => collect_rows(ch, true, rows),
                    "tbody" | "tfoot" => collect_rows(ch, false, rows),
                    "tr" => {
                        let mut cells = Vec::new();
                        let mut all_th = true;
                        for cell in ch.children.borrow().iter() {
                            if let NodeData::Element { name: cn, attrs: ca, .. } = &cell.data {
                                let ct = cn.local.as_ref().to_ascii_lowercase();
                                if ct == "th" || ct == "td" {
                                    if ct != "th" {
                                        all_th = false;
                                    }
                                    let ca_ref = ca.borrow();
                                    let align = detect_cell_align(&ca_ref);
                                    let raw = render_inline_children(cell, true);
                                    let cleaned = escape_table_cell(&raw);
                                    cells.push((cleaned, align));
                                }
                            }
                        }
                        if !cells.is_empty() {
                            rows.push(Row { is_head: in_thead || all_th, cells });
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let mut rows = Vec::new();
    collect_rows(table, false, &mut rows);
    if rows.is_empty() {
        return None;
    }
    let col_count = rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
    if col_count == 0 {
        return None;
    }

    let (header, body) = if rows[0].is_head {
        (&rows[0], &rows[1..])
    } else {
        (&rows[0], &rows[1..])
    };

    let fmt_row = |cells: &[(String, &str)]| -> String {
        let mut s = String::from("|");
        for i in 0..col_count {
            let txt = cells.get(i).map_or("", |(t, _)| t.as_str());
            s.push(' ');
            s.push_str(txt);
            s.push_str(" |");
        }
        s
    };

    let mut sep = String::from("|");
    for i in 0..col_count {
        let align = header
            .cells
            .get(i)
            .map(|(_, a)| *a)
            .filter(|a| *a != "---")
            .or_else(|| body.first().and_then(|r| r.cells.get(i)).map(|(_, a)| *a))
            .unwrap_or("---");
        sep.push(' ');
        sep.push_str(align);
        sep.push_str(" |");
    }

    let mut out = Vec::with_capacity(2 + body.len());
    out.push(fmt_row(&header.cells));
    out.push(sep);
    for r in body {
        out.push(fmt_row(&r.cells));
    }
    Some(out.join("\n"))
}

fn detect_cell_align(attrs: &[html5ever::Attribute]) -> &'static str {
    let raw = attr_val(attrs, "align").or_else(|| attr_val(attrs, "style").and_then(|s| style_prop(&s, "text-align")));
    match raw.as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("left") => ":---",
        Some("center") => ":---:",
        Some("right") => "---:",
        _ => "---",
    }
}

fn escape_table_cell(s: &str) -> String {
    let collapsed = collapse_inline_paragraph(s);
    collapsed.replace('|', "\\|").replace('\n', "<br>")
}

fn render_inline_children(node: &markup5ever_rcdom::Handle, in_table: bool) -> String {
    let mut out = String::new();
    for ch in node.children.borrow().iter() {
        render_inline(ch, &mut out, in_table);
    }
    out
}

fn render_inline(node: &markup5ever_rcdom::Handle, out: &mut String, in_table: bool) {
    use markup5ever_rcdom::NodeData;
    match &node.data {
        NodeData::Text { contents } => push_collapsed_ws(out, &contents.borrow()),
        NodeData::Element { name, attrs, .. } => {
            let tag = name.local.as_ref().to_ascii_lowercase();
            let attrs = attrs.borrow();
            if is_skipped_tag(&tag) || is_hidden_element(&attrs) {
                return;
            }
            match tag.as_str() {
                "br" => {
                    if in_table {
                        out.push_str("<br>");
                    } else {
                        out.push_str("  \n");
                    }
                }
                "input" if attr_val(&attrs, "type").is_some_and(|t| t.eq_ignore_ascii_case("checkbox")) => {}
                "strong" => wrap_inline_marker(out, &render_inline_children(node, in_table), "**"),
                "b" => {
                    let inner = render_inline_children(node, in_table);
                    if is_non_bold_wrapper(&tag, &attrs) {
                        out.push_str(&inner);
                    } else {
                        wrap_inline_marker(out, &inner, "**");
                    }
                }
                "em" | "i" => wrap_inline_marker(out, &render_inline_children(node, in_table), "*"),
                "del" | "s" | "strike" => wrap_inline_marker(out, &render_inline_children(node, in_table), "~~"),
                "mark" => wrap_inline_marker(out, &render_inline_children(node, in_table), "=="),
                "code" | "kbd" | "samp" | "tt" => {
                    let raw = collect_plain_text(node);
                    if !raw.is_empty() {
                        push_inline_code(out, &raw);
                    }
                }
                "a" => {
                    let label = render_inline_children(node, in_table);
                    let href = attr_val(&attrs, "href").unwrap_or_default();
                    let href = href.trim();
                    if href.is_empty() || !is_safe_paste_href(href) {
                        out.push_str(&label);
                    } else {
                        let trimmed = label.trim();
                        if trimmed.is_empty() {
                            out.push_str(href);
                        } else {
                            let lead = &label[..label.len() - label.trim_start().len()];
                            let trail = &label[label.trim_end().len()..];
                            out.push_str(lead);
                            out.push('[');
                            out.push_str(trimmed);
                            out.push_str("](");
                            out.push_str(href);
                            out.push(')');
                            out.push_str(trail);
                        }
                    }
                }
                "img" => {
                    let src = attr_val(&attrs, "src").unwrap_or_default();
                    let src = src.trim();
                    if !src.is_empty() && !src.to_ascii_lowercase().starts_with("javascript:") {
                        let alt = attr_val(&attrs, "alt").unwrap_or_default().replace(['[', ']'], "");
                        out.push_str("![");
                        out.push_str(alt.trim());
                        out.push_str("](");
                        out.push_str(src);
                        out.push(')');
                    }
                }
                "math" => {
                    if let Some(tex) = extract_math_annotation(node) {
                        let t = tex.trim();
                        if !t.is_empty() {
                            out.push('$');
                            out.push_str(t);
                            out.push('$');
                        }
                    } else {
                        out.push_str(collect_plain_text(node).trim());
                    }
                }
                "span" => {
                    let (bold, italic, strike, mark, mono) = span_styles(&attrs);
                    let inner = render_inline_children(node, in_table);
                    if mono && !bold && !italic && !strike && !mark && !inner.trim().is_empty() && !inner.contains('\n') {
                        push_inline_code(out, inner.trim());
                        return;
                    }
                    let mut styled = inner;
                    if italic {
                        let mut tmp = String::new();
                        wrap_inline_marker(&mut tmp, &styled, "*");
                        styled = tmp;
                    }
                    if bold {
                        let mut tmp = String::new();
                        wrap_inline_marker(&mut tmp, &styled, "**");
                        styled = tmp;
                    }
                    if strike {
                        let mut tmp = String::new();
                        wrap_inline_marker(&mut tmp, &styled, "~~");
                        styled = tmp;
                    }
                    if mark {
                        let mut tmp = String::new();
                        wrap_inline_marker(&mut tmp, &styled, "==");
                        styled = tmp;
                    }
                    out.push_str(&styled);
                }
                "p" | "div" if in_table => {
                    let inner = render_inline_children(node, true);
                    let trimmed = inner.trim();
                    if !trimmed.is_empty() {
                        if !out.is_empty() && !out.ends_with("<br>") && !out.ends_with('\n') {
                            out.push_str("<br>");
                        }
                        out.push_str(trimmed);
                    }
                }
                _ => {
                    for ch in node.children.borrow().iter() {
                        render_inline(ch, out, in_table);
                    }
                }
            }
        }
        _ => {}
    }
}

fn wrap_inline_marker(out: &mut String, inner: &str, marker: &str) {
    let trimmed = inner.trim();
    if trimmed.is_empty() {
        out.push_str(inner);
        return;
    }
    let lead = &inner[..inner.len() - inner.trim_start().len()];
    let trail = &inner[inner.trim_end().len()..];
    out.push_str(lead);
    out.push_str(marker);
    out.push_str(trimmed);
    out.push_str(marker);
    out.push_str(trail);
}

fn push_inline_code(out: &mut String, raw: &str) {
    let text = raw.replace('\n', " ");
    let mut ticks = 1usize;
    while text.contains(&"`".repeat(ticks)) {
        ticks += 1;
    }
    let fence = "`".repeat(ticks);
    let pad = text.starts_with('`') || text.ends_with('`');
    out.push_str(&fence);
    if pad {
        out.push(' ');
    }
    out.push_str(&text);
    if pad {
        out.push(' ');
    }
    out.push_str(&fence);
}

fn is_safe_paste_href(href: &str) -> bool {
    let low = href.trim().to_ascii_lowercase();
    !low.starts_with("javascript:") && !low.starts_with("vbscript:") && !low.starts_with("data:text/html")
}

fn extract_math_annotation(node: &markup5ever_rcdom::Handle) -> Option<String> {
    use markup5ever_rcdom::NodeData;
    if let NodeData::Element { name, attrs, .. } = &node.data {
        let tag = name.local.as_ref().to_ascii_lowercase();
        let attrs = attrs.borrow();
        if tag == "annotation" && attr_val(&attrs, "encoding").is_some_and(|e| e.to_ascii_lowercase().contains("tex")) {
            let txt = collect_plain_text(node);
            if !txt.trim().is_empty() {
                return Some(txt);
            }
        }
    }
    for ch in node.children.borrow().iter() {
        if let Some(found) = extract_math_annotation(ch) {
            return Some(found);
        }
    }
    None
}

fn collect_plain_text(node: &markup5ever_rcdom::Handle) -> String {
    use markup5ever_rcdom::NodeData;
    let mut out = String::new();
    match &node.data {
        NodeData::Text { contents } => out.push_str(&contents.borrow()),
        NodeData::Element { name, attrs, .. } => {
            let tag = name.local.as_ref().to_ascii_lowercase();
            let attrs = attrs.borrow();
            if is_skipped_tag(&tag) || is_hidden_element(&attrs) {
                return out;
            }
            for ch in node.children.borrow().iter() {
                out.push_str(&collect_plain_text(ch));
            }
        }
        _ => {}
    }
    out
}

fn push_collapsed_ws(out: &mut String, s: &str) {
    let mut prev_ws = out.ends_with([' ', '\t', '\n']);
    for ch in s.chars() {
        if ch == '\u{00a0}' {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
}

fn collapse_single_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn collapse_inline_paragraph(s: &str) -> String {
    let lines: Vec<String> = s
        .split('\n')
        .map(|line| {
            let hard = line.ends_with("  ");
            let trimmed = line.trim();
            if hard && !trimmed.is_empty() {
                format!("{trimmed}  ")
            } else {
                trimmed.to_string()
            }
        })
        .collect();
    let joined = lines.join("\n");
    joined.trim().to_string()
}

fn strip_word_bullet_prefix(s: &str) -> String {
    let t = s.trim_start();
    for prefix in ["•", "·", "o ", "§", "", "▪", "– ", "- "] {
        if let Some(rest) = t.strip_prefix(prefix) {
            return rest.trim_start().to_string();
        }
    }
    t.to_string()
}

fn join_markdown_blocks(blocks: &[String]) -> String {
    let mut out = String::new();
    for blk in blocks {
        let trimmed = blk.trim_matches('\n');
        if trimmed.trim().is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(trimmed);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{format_image_paste, html_to_markdown, smart_url_paste};

    #[test]
    fn smart_url_paste_wraps_single_line_selection() {
        let text = "Read Tarn docs here.";
        let lo = text.find("Tarn docs").unwrap();
        let hi = lo + "Tarn docs".len();
        let (wrapped, end) = smart_url_paste(text, lo, hi, "https://tarn.app/docs").unwrap();
        assert_eq!(wrapped, "[Tarn docs](https://tarn.app/docs)");
        assert_eq!(end, lo + wrapped.len());
        assert!(smart_url_paste(text, lo, lo, "https://tarn.app").is_none(), "empty selection does not wrap");
        assert!(smart_url_paste(text, lo, hi, "plain text").is_none(), "non-URL paste does not wrap");
        assert!(smart_url_paste("line1\nline2", 0, 11, "https://tarn.app").is_none(), "multi-line selection does not wrap");
        assert!(smart_url_paste("https://a.com", 0, 13, "https://b.com").is_none(), "URL selection replaces normally");
    }

    #[test]
    fn format_image_paste_preserves_indent_and_card_body() {
        let img = vec!["![shot](attachments/shot.png)".to_string()];

        // Source mode plain prose at end of line.
        assert_eq!(format_image_paste("Hello", 5, 5, &img, false, false), "\n![shot](attachments/shot.png)\n");

        // Source mode on an already-indented blank line keeps the indent without stripping it.
        assert_eq!(format_image_paste("- [ ] Task\n  ", 13, 13, &img, false, false), "![shot](attachments/shot.png)\n");

        // Kanban card mini-editor on the title line puts image as an indented body block.
        let card = "- [ ] Fix paste";
        assert_eq!(
            format_image_paste(card, card.len(), card.len(), &img, true, true),
            "\n\n  ![shot](attachments/shot.png)"
        );

        // Kanban card mini-editor after Enter+Enter (col 0 blank line) still indents into the card.
        let card_blank = "- [ ] Fix paste\n\n";
        assert_eq!(
            format_image_paste(card_blank, card_blank.len(), card_blank.len(), &img, true, true),
            "  ![shot](attachments/shot.png)"
        );

        // Kanban card mini-editor at end of an indented body line keeps body indent.
        let card_body = "- [ ] Fix paste\n\n  Details";
        assert_eq!(
            format_image_paste(card_body, card_body.len(), card_body.len(), &img, true, true),
            "\n  ![shot](attachments/shot.png)"
        );
    }

    #[test]
    fn html_to_markdown_converts_rich_web_elements() {
        let html = r#"
            <style>.ignored { color: red; }</style>
            <script>alert(1)</script>
            <h1>Project Plan</h1>
            <p>Hello <strong>bold </strong>and <em>italic</em>, <del>old</del>, <mark>key</mark>, <code>x`y</code>, and <a href="https://tarn.app">Tarn</a>.</p>
            <blockquote><p>Quoted insight.</p></blockquote>
            <ul>
              <li><input type="checkbox" checked> Done item</li>
              <li><input type="checkbox"> Open item
                <ol start="2"><li>Nested step</li></ol>
              </li>
            </ul>
            <table>
              <thead><tr><th align="left">Name</th><th align="right">Score</th></tr></thead>
              <tbody><tr><td>Alpha</td><td>99</td></tr></tbody>
            </table>
            <pre><code class="language-rust">fn main() {}</code></pre>
            <hr>
            <p><img src="https://example.com/a.png" alt="Diagram"></p>
        "#;
        let md = html_to_markdown(html).expect("formatted HTML converts");
        assert!(!md.contains("ignored") && !md.contains("alert(1)"));
        assert!(md.contains("# Project Plan"));
        assert!(md.contains("**bold** and *italic*, ~~old~~, ==key==, ``x`y``, and [Tarn](https://tarn.app)."));
        assert!(md.contains("> Quoted insight."));
        assert!(md.contains("- [x] Done item"));
        assert!(md.contains("- [ ] Open item\n  2. Nested step"));
        assert!(md.contains("| Name | Score |\n| :--- | ---: |\n| Alpha | 99 |"));
        assert!(md.contains("```rust\nfn main() {}\n```"));
        assert!(md.contains("---"));
        assert!(md.contains("![Diagram](https://example.com/a.png)"));
    }

    #[test]
    fn html_to_markdown_cleans_word_and_google_docs_boilerplate() {
        let word_html = "Version:0.9\r\nStartHTML:00000000\r\n<html><head><meta name=Generator content=\"Microsoft Word 15\"><style>p.MsoNormal{margin:0;}</style></head><body><!--StartFragment--><!--[if gte mso 9]><xml><w:WordDocument/></xml><![endif]--><p class=\"MsoHeading2\">Quarterly Review</p><p class=\"MsoListParagraph\" style=\"mso-list:l0 level1 lfo1\"><span style=\"mso-list:Ignore\">·&nbsp;&nbsp;</span>First point</p><p class=\"MsoListParagraph\" style=\"mso-list:l0 level2 lfo1\"><span style=\"mso-list:Ignore\">o&nbsp;</span>Sub point</p><!--EndFragment--></body></html>";
        let md = html_to_markdown(word_html).expect("Word HTML converts");
        assert_eq!(md, "## Quarterly Review\n\n- First point\n  - Sub point");

        let gdocs_html = r#"<b style="font-weight:normal;" id="docs-internal-guid-abc123"><p>Regular text with <span style="font-weight:700">bold</span> and <span style="font-style:italic">italic</span>.</p></b>"#;
        let gmd = html_to_markdown(gdocs_html).expect("Google Docs HTML converts");
        assert_eq!(gmd, "Regular text with **bold** and *italic*.");
    }

    #[test]
    fn html_to_markdown_returns_none_for_plain_unformatted_wrappers() {
        assert!(html_to_markdown("<div><span>Plain text copied from terminal</span></div>").is_none());
        assert!(html_to_markdown("<meta charset='utf-8'><span># Already markdown</span>").is_none());
    }

    #[test]
    fn html_to_markdown_extracts_katex_mathml_annotations() {
        let html = r#"<p>Energy <math xmlns="http://www.w3.org/1998/Math/MathML"><semantics><mrow><mi>E</mi></mrow><annotation encoding="application/x-tex">E = mc^2</annotation></semantics></math>.</p>"#;
        let md = html_to_markdown(html).expect("MathML converts");
        assert_eq!(md, "Energy $E = mc^2$.");
    }

    #[test]
    fn runtime_html_paste_plain_paste_and_rich_copy() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-pmd05-rt-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, "", crate::app::Mode::Source);
        let clip = rune::clipboard::memory();
        rt.use_clipboard(&clip);
        rt.update(|s, tx| s.focus_editor(tx));
        rt.frame(1.0 / 60.0);

        // 1. Pasting formatted HTML converts to Markdown in Source editor.
        rt.paste_content(
            rune::ClipboardContent::new("Heading Bold")
                .with_html("<!--StartFragment--><h2>Heading</h2><p><strong>Bold</strong> and <mark>marked</mark></p><!--EndFragment-->"),
        );
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.active_text(), "## Heading\n\n**Bold** and ==marked==");

        // 2. Ctrl+Shift+V pastes plain text verbatim without HTML conversion.
        clip.set_content(
            rune::ClipboardContent::new("\nplain literal")
                .with_html("<h1>Should Not Convert</h1>"),
        );
        rt.key(rune::KeyEvent {
            key: rune::Key::Command('v'),
            mods: rune::Mods { cmd: true, ctrl: !cfg!(target_os = "macos"), shift: true, ..Default::default() },
        });
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.active_text().ends_with("\nplain literal"), "Ctrl+Shift+V pastes plain text: {:?}", rt.state.active_text());

        // 3. Copy as rich text / HTML writes both HTML and plain text fallback to clipboard.
        rt.update(|s, tx| {
            s.cur_edit().set_selection(0, 0);
            s.copy_selection_or_note_rich_html(tx);
        });
        rt.frame(1.0 / 60.0);
        let copied_html = clip
            .content()
            .and_then(|c| c.html().map(str::to_string))
            .expect("HTML flavor written to clipboard");
        let copied_plain = clip.text().map(|z| z.to_string()).expect("plain text fallback written");
        assert!(copied_html.contains("<h2 id=\"heading\">Heading</h2>"), "rich HTML copied: {copied_html}");
        assert!(copied_html.contains("<strong>Bold</strong>") && copied_html.contains("<mark>marked</mark>"));
        assert!(copied_plain.contains("Heading") && copied_plain.contains("Bold and marked"));
        assert_eq!(rt.state.reader.toast.as_ref().map(|t| t.0.as_str()), Some("Copied as rich text / HTML"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Insert image starts in the note's own folder, then in the folder the last image came from.
    #[test]
    fn insert_image_starts_in_the_notes_folder_then_where_the_last_image_came_from() {
        let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("tarn-pick-image-{}", std::process::id()));
        let (mut rt, _) = crate::bench::open(&dir, "", crate::app::Mode::Source);
        let (root, photos) = (dir.join("notes"), dir.join("Photos"));
        std::fs::create_dir_all(root.join("Trips")).unwrap();
        std::fs::write(root.join("Trips/Lisbon.md"), "# Lisbon\n").unwrap();
        std::fs::create_dir_all(&photos).unwrap();
        std::fs::write(photos.join("tram.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        let start = |rt: &mut rune::Runtime<crate::app::App>| {
            rt.update(|s, tx| s.pick_image(tx));
            rt.file_dialog().and_then(|(_, o)| o.directory.clone()).expect("the chooser is up with a folder")
        };

        let r = root.clone();
        rt.update(move |s, tx| {
            s.open_vault(r, tx);
            s.open_file("Trips/Lisbon.md", None, tx);
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(start(&mut rt), root.join("Trips"), "the first image comes from the note's folder");
        rt.resolve_file_dialog(Some(photos.join("tram.png"))).unwrap();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.active_text().contains("tram.png"), "the image is linked: {:?}", rt.state.active_text());

        assert_eq!(start(&mut rt), photos, "the next one starts where the last came from");
        rt.resolve_file_dialog(None).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
