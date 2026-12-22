//! Settings: Sync & backup. "Test connection" checks the form, then reaches the store; once it
//! passes, notes sync on save, every 5 minutes or by hand.

use rune::{Color, El, TextEdit, Tx, col, row, text, text_input};

use super::V;
use super::settings::{block, body_width, desc_text, row_};
use super::components::{Hint, Button, error_line, label, mono_box, seg, settings_seg, switch};
use crate::app::{App, SyncStatus};
pub use crate::sync::{PROVIDERS, Provider};
use super::styles::{self, literal, sans, scale, weight};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Secret,
    Choice,
    Area,
    Read,
}

pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub wide: bool,
    pub req: bool,
    pub def: String,
    pub hint: &'static str,
    pub ph: &'static str,
    pub opts: Vec<(&'static str, &'static str)>,
    pub value: String,
}

fn f(key: &'static str, label: &'static str) -> Field {
    Field { key, label, kind: Kind::Text, wide: false, req: true, def: String::new(), hint: "", ph: "", opts: Vec::new(), value: String::new() }
}

impl Field {
    fn kind(mut self, k: Kind) -> Self {
        self.kind = k;
        self
    }
    fn wide(mut self) -> Self {
        self.wide = true;
        self
    }
    fn opt(mut self) -> Self {
        self.req = false;
        self
    }
    fn def(mut self, d: impl Into<String>) -> Self {
        self.def = d.into();
        self
    }
    fn ph(mut self, p: &'static str) -> Self {
        self.ph = p;
        self
    }
    fn hint(mut self, h: &'static str) -> Self {
        self.hint = h;
        self
    }
    fn opts(mut self, o: Vec<(&'static str, &'static str)>) -> Self {
        self.opts = o;
        self
    }
    fn value(mut self, v: String) -> Self {
        self.value = v;
        self
    }
}

pub fn provider(id: &str) -> &'static Provider {
    PROVIDERS.iter().find(|p| p.id == id).unwrap_or(&PROVIDERS[0])
}

/// The form for one provider, as the design's `syncSpec` builds it.
pub fn spec(s: &App, pid: &str) -> Vec<Field> {
    let cfg = s.settings().sync.cfg.get(pid).cloned().unwrap_or_default();
    let val = |k: &str, d: &str| cfg.get(k).filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| d.to_string());
    let vault = s.vault.as_ref().map_or(String::new(), |v| v.name.clone());
    let prefix = || f("prefix", "Remote folder").opt().def(format!("tarn/{vault}/")).hint("inside the bucket");
    let mut out = Vec::new();
    match pid {
        "none" => return out,
        "azure" => {
            out.push(f("account", "Storage account").ph("mynotesstorage"));
            out.push(f("container", "Container").ph("notes"));
            out.push(f("azAuth", "Sign in with").kind(Kind::Choice).wide().opt().def("key").opts(vec![("key", "account key"), ("sas", "SAS token")]));
            out.push(f("azKey", if val("azAuth", "key") == "sas" { "SAS token" } else { "Account key" }).kind(Kind::Secret).wide());
            out.push(prefix());
            let ep = format!("https://{}.blob.core.windows.net/{}", val("account", "<account>"), val("container", "<container>"));
            out.push(f("ep", "Endpoint").kind(Kind::Read).wide().opt().value(ep));
            return out;
        }
        "gcs" => {
            out.push(f("bucket", "Bucket").ph("my-notes"));
            out.push(prefix());
            out.push(f("gcsAuth", "Sign in with").kind(Kind::Choice).wide().opt().def("sa").opts(vec![("sa", "service account key"), ("hmac", "HMAC keys")]));
            if val("gcsAuth", "sa") == "sa" {
                out.push(f("gcsJson", "Service account key").kind(Kind::Area).wide().hint("paste the JSON key file").ph("{ \"type\": \"service_account\", \"project_id\": \"…\" }"));
            } else {
                out.push(f("hmacId", "Access ID"));
                out.push(f("hmacSecret", "Secret").kind(Kind::Secret));
            }
            let ep = format!("https://storage.googleapis.com/{}", val("bucket", "<bucket>"));
            out.push(f("ep", "Endpoint").kind(Kind::Read).wide().opt().value(ep));
            return out;
        }
        _ => {}
    }
    let pv = provider(pid);
    if !pv.regions.is_empty() {
        out.push(f("region", "Region").kind(Kind::Choice).wide().opt().opts(pv.regions.to_vec()).def(pv.regions[0].0));
    }
    if pid == "r2" {
        out.push(f("accountId", "Account ID").wide().ph("from the R2 overview page"));
    }
    if pid == "custom" {
        out.push(f("endpoint", "Endpoint").wide().ph("https://minio.example.com:9000"));
        out.push(f("region", "Region").opt().def("us-east-1"));
        out.push(f("addressing", "Addressing").kind(Kind::Choice).opt().def("path").opts(vec![("path", "path-style"), ("vhost", "virtual-hosted")]));
    }
    out.push(f("bucket", if pid == "do" { "Space name" } else { "Bucket" }).ph("my-notes"));
    out.push(prefix());
    out.push(f("accessKey", if pid == "b2" { "Key ID" } else { "Access key ID" }));
    out.push(f("secretKey", if pid == "b2" { "Application key" } else { "Secret access key" }).kind(Kind::Secret));
    let region = val("region", pv.regions.first().map_or("", |r| r.0));
    let ep = match pid {
        "s3" => Some(format!("https://s3.{region}.amazonaws.com")),
        "hetzner" => Some(format!("https://{region}.your-objectstorage.com")),
        "r2" => Some(format!("https://{}.r2.cloudflarestorage.com", val("accountId", "<account-id>"))),
        "b2" => Some(format!("https://s3.{region}.backblazeb2.com")),
        "do" => Some(format!("https://{region}.digitaloceanspaces.com")),
        "wasabi" => Some(format!("https://s3.{region}.wasabisys.com")),
        "scaleway" => Some(format!("https://s3.{region}.scw.cloud")),
        "ovh" => Some(format!("https://s3.{region}.io.cloud.ovh.net")),
        _ => None,
    };
    if let Some(ep) = ep {
        out.push(f("ep", "Endpoint").kind(Kind::Read).wide().opt().value(ep));
    }
    out
}

fn cfg_value(s: &App, pid: &str, key: &str) -> Option<String> {
    if key == "prefix" {
        return Some(s.remote_folder());
    }
    s.settings().sync.cfg.get(pid).and_then(|c| c.get(key)).cloned()
}

/// The text field's key. The remote folder belongs to the open notes folder, so its field does too.
fn field_key(s: &App, pid: &str, key: &str) -> String {
    match (key, &s.vault) {
        ("prefix", Some(v)) => format!("sync:prefix:{}", v.path.display()),
        _ => format!("sync:{pid}:{key}"),
    }
}

pub fn set_cfg(s: &mut App, key: &str, v: String) {
    let pid = s.settings().sync.provider.clone();
    if key == "prefix" {
        if let Some(path) = s.vault.as_ref().map(|v| v.path.to_string_lossy().into_owned()) {
            s.settings_mut().sync.folders.insert(path, v);
        }
    } else {
        s.settings_mut().sync.cfg.entry(pid).or_default().insert(key.to_string(), v);
    }
    s.sync_changed();
    s.sync_status = match std::mem::replace(&mut s.sync_status, SyncStatus::Idle) {
        SyncStatus::Error { msg, missing } => SyncStatus::Error { msg, missing: missing.into_iter().filter(|m| m != key).collect() },
        _ => SyncStatus::Idle,
    };
}

pub fn test_sync(s: &mut App) {
    let pid = s.settings().sync.provider.clone();
    let fields = spec(s, &pid);
    let missing: Vec<&Field> = fields
        .iter()
        .filter(|d| d.req && cfg_value(s, &pid, d.key).filter(|v| !v.trim().is_empty()).is_none() && d.def.trim().is_empty())
        .collect();
    if !missing.is_empty() {
        let names: Vec<String> = missing.iter().map(|d| d.label.to_lowercase()).collect();
        s.sync_status = SyncStatus::Error { msg: format!("Fill in {}.", names.join(", ")), missing: missing.iter().map(|d| d.key.to_string()).collect() };
        return;
    }
    if s.settings().sync.encrypt && s.settings().sync.pass.chars().count() < 12 {
        s.sync_status = SyncStatus::Error { msg: "The passphrase needs at least 12 characters.".into(), missing: Vec::new() };
        return;
    }
    s.start_test();
}

pub fn sync(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let sy = &s.settings().sync;
    let pid = sy.provider.clone();
    const PROVIDER_CARD_H: f32 = 60.0;
    let w = body_width(v);
    let cols = (((w + 8.0) / 158.0).floor() as usize).max(1);
    let card_w = (w - 8.0 * (cols as f32 - 1.0)) / cols as f32;
    let mut grid = col().key("providers").w_full().gap(8.0).mt(16.0).role("radiogroup").focus_group();
    let mut line = row().key("prow-0").w_full().gap(8.0);
    for (i, pv) in PROVIDERS.iter().enumerate() {
        if i > 0 && i % cols == 0 {
            grid = grid.child(line);
            line = row().key(format!("prow-{}", i / cols)).w_full().gap(8.0);
        }
        let on = pv.id == pid;
        let id = pv.id;
        let inner = col()
            .w_full()
            .gap(4.0)
            .child(text(pv.name).font(sans(scale::BODY, weight::MEDIUM)).color(p.ink).truncate().max_w(card_w - 26.0))
            .child(text(pv.kind).font(styles::small()).color(if on { p.acc } else { p.mute }).truncate().max_w(card_w - 26.0));
        let card = super::components::choice_card(p, format!("pv-{id}"), pv.name, on, None, move |s: &mut App, _: &mut Tx| {
            if s.settings().sync.provider != id {
                s.settings_mut().sync.provider = id.into();
                s.sync_changed();
                s.sync_status = SyncStatus::Idle;
            }
        })
        .size(card_w, PROVIDER_CARD_H)
        .py(super::tokens::space::PX_8)
        .px(super::tokens::space::PX_12)
        .child(inner);
        line = line.child(card);
    }
    grid = grid.child(line);
    let mut c = col().key("sync-set").w_full().child(
        block(v, "backend", "Storage backend", Some(&crate::md::pretty("Notes always live on this computer first. A backend keeps a copy in object storage you control."))).child(grid),
    );
    if pid == "none" {
        return c;
    }
    let pv = provider(&pid);
    let missing: Vec<String> = match &s.sync_status {
        SyncStatus::Error { missing, .. } => missing.clone(),
        _ => Vec::new(),
    };
    // The design's two-column grid: wide fields take a row, others pair up.
    let mut form = col().key("fields").w_full().gap(16.0).mt(16.0);
    let mut pending: Vec<El> = Vec::new();
    let fields = spec(s, &pid);
    let half = (w - 12.0) / 2.0;
    for fd in &fields {
        let fe = field(v, &pid, fd, missing.iter().any(|k| k == fd.key));
        if fd.wide {
            if !pending.is_empty() {
                form = form.child(row().w_full().gap(12.0).children(pending.drain(..)));
            }
            form = form.child(fe.w_full());
        } else {
            pending.push(fe.w(half));
            if pending.len() == 2 {
                form = form.child(row().w_full().gap(12.0).children(pending.drain(..)));
            }
        }
    }
    if !pending.is_empty() {
        form = form.child(row().w_full().gap(12.0).children(pending.drain(..)));
    }
    c = c.child(block(v, "provider-form", pv.full, None).pb(16.0).child(form));
    let when = |id: &'static str, l: &str| seg(l, sy.when == id, move |s, _| s.settings_mut().sync.when = id.into());
    c = c.child(row_(v, "when", "When to sync", Some("On save uploads a note a moment after you stop typing."), settings_seg(v, "when-seg", vec![when("save", "On save"), when("interval", "Every 5 min"), when("manual", "Manually")])));
    let enc = sy.encrypt;
    c = c.child(row_(
        v,
        "encrypt",
        "Encrypt before upload",
        Some("Notes are encrypted on this computer, so the provider only stores ciphertext."),
        switch(v, "enc-switch", enc, "Encrypt before upload", |s, _| {
            let e = s.settings().sync.encrypt;
            s.settings_mut().sync.encrypt = !e;
            s.sync_changed();
        }),
    ));
    if enc {
        let pass = sy.pass.clone();
        c = c.child(
            col()
                .key("pass")
                .w_full()
                .gap(8.0)
                .pb(16.0)
                .child(label("Passphrase", styles::control_medium(), p.ink2))
                .child(super::components::literal_field(v, "pass", "Passphrase", pass, "At least 12 characters", true, false, 320.0, |s, t| {
                    s.settings_mut().sync.pass = t;
                    s.sync_changed();
                }))
                .child(label("If you lose this passphrase, the remote copy can't be recovered.", styles::control(), p.mute)),
        );
    }
    let (msg, is_err, color) = match &s.sync_status {
        SyncStatus::Idle if sy.connected && s.sync.error.is_some() => (format!("The last sync failed. {}", s.sync.error.clone().unwrap_or_default()), true, p.err),
        SyncStatus::Idle if sy.connected => (
            match sy.last_sync {
                Some(t) => format!("Connected. Last synced {}.", crate::sync::app::ago(t)),
                None => "Connected. Not synced yet.".to_string(),
            },
            false,
            p.mute,
        ),
        SyncStatus::Idle => ("Not connected yet.".to_string(), false, p.mute),
        SyncStatus::Testing { msg } => (msg.clone(), false, p.mute),
        SyncStatus::Error { msg, .. } => (msg.clone(), true, p.err),
        SyncStatus::Ok { msg } => (msg.clone(), false, p.ink2),
    };
    let status_el = if is_err {
        error_line(p, msg).grow(1.0).min_w(180.0)
    } else {
        text(msg).font(styles::desc()).color(color).wrap().grow(1.0).min_w(180.0)
    };
    let working = s.sync.testing() || s.sync.busy();
    c = c.child(
        row()
            .key("sync-actions")
            .w_full()
            .flex_wrap()
            .gap(8.0)
            .pt(16.0)
            .pb(4.0)
            .center_y()
            .border_sides([super::tokens::border::HAIRLINE, 0.0, 0.0, 0.0], p.line)
            .border_layout()
            .child(
                Button::primary(p, "test", if s.sync.testing() { "Working…" } else { "Test connection" })
                    .busy(s.sync.testing())
                    .disabled(s.sync.busy() && !s.sync.testing())
                    .on_press(|s, _| {
                        if !s.sync.testing() && !s.sync.busy() {
                            test_sync(s);
                        }
                    }),
            )
            .children(if sy.connected && !working {
                vec![Button::outline(p, "sync-now", "Sync now").on_press(|s, _| s.sync_now())]
            } else {
                Vec::new()
            })
            .child(status_el),
    );
    c.child(text("Keys and passphrases are stored as plain text in Tarn's local settings file (0600 permissions), never inside the notes folder.").font(styles::control().lh(17.0)).color(p.mute).pt(14.0).wrap().w_full())
}

fn field(v: V, pid: &str, fd: &Field, bad: bool) -> El {
    let p = v.p;
    let s = v.s;
    let value = if fd.kind == Kind::Read { fd.value.clone() } else { cfg_value(s, pid, fd.key).unwrap_or_else(|| fd.def.clone()) };
    let head = row()
        .key("head")
        .w_full()
        .gap(8.0)
        .justify_between()
        .child(label(fd.label, styles::control_medium(), p.ink2))
        .child(text(fd.hint).font(styles::small()).color(p.mute).truncate().shrink().min_w(0.0).mt(super::baseline_shift(styles::control_medium(), styles::small())));
    let mut c = col().key(format!("f-{}", fd.key)).gap(8.0).min_w(0.0).child(head);
    let key = fd.key;
    match fd.kind {
        Kind::Text | Kind::Secret => {
            c = c.child(super::components::literal_field(v, &field_key(s, pid, key), fd.label, value, fd.ph, fd.kind == Kind::Secret, bad, f32::INFINITY, move |s, t| set_cfg(s, key, t)));
        }
        Kind::Choice => {
            let mut r = row().key("opts").w_full().flex_wrap().gap(8.0).role("radiogroup").focus_group();
            for (i, (ov, ol)) in fd.opts.iter().enumerate() {
                let on = value == *ov;
                let ov = *ov;
                r = r.child(
                    super::components::choice_pill(p, format!("o-{i}"), *ol, on, true, move |s: &mut App, _: &mut Tx| set_cfg(s, key, ov.into()))
                        .child(label(*ol, sans(12.0, 400.0), if on { p.acc } else { p.ink2 })),
                );
            }
            c = c.child(r);
        }
        Kind::Area => {
            let fk = format!("sync:{pid}:{key}");
            let edit = s.fields.get(&fk).cloned().unwrap_or_else(|| TextEdit::new(value.clone()));
            let focused = edit.focused;
            let init = value.clone();
            let fk2 = fk.clone();
            c = c.child(
                super::components::area_frame(p, "area", 84.0, bad, focused).child(
                    text_input(&edit, literal(scale::MONO_SM))
                        .key(fk.clone())
                        .w_full()
                        .color(p.ink)
                        .label(fd.label)
                        .hint(fd.ph, super::styles::placeholder_ink(p))
                        .caret(p.ink, p.sel)
                        .on_edit(move |s: &mut App| s.field(&fk, || init.clone()))
                        .on_submit(|s: &mut App, _| {
                            let _ = s;
                        })
                        .on_input_change(move |s: &mut App, _| {
                            let t = s.fields.get(&fk2).map(|e| e.text.clone()).unwrap_or_default();
                            set_cfg(s, key, t);
                        })
                        .on_input_key(|_: &mut App, ev: &rune::KeyEvent, tx: &mut rune::Tx| crate::keys::esc_again(ev, tx)),
                ),
            );
        }
        Kind::Read => {
            c = c.child(mono_box(p, format!("read-{}", fd.key), value, true));
        }
    }
    let _ = (desc_text, Color::TRANSPARENT);
    c
}
