//! Settings: MCP. `tarn mcp --folder <path>` is the stdio server an AI app starts; the HTTP
//! transport runs inside this window while it is open.

use rune::{El, Tx, col, el, row, text};

use super::V;
use super::components::{
    Button, Control, Highlight, checkbox_box, choice_pill, label, literal_field, mono_box, secret_display, seg,
    settings_seg, settings_seg_literal, status_dot, switch, tag_badge,
};
use super::settings::{block, row_};
use super::tokens::{Zone, border, radius, space, state};
use crate::app::App;
use crate::store::{MCP_TOOLS, new_token};
use super::styles::{self, literal, scale};

pub fn config_json(v: V) -> String {
    config_json_with(v, false)
}

fn config_json_with(v: V, masked: bool) -> String {
    let s = v.s;
    let m = &s.settings().mcp;
    let path = s.vault.as_ref().map_or_else(String::new, |x| x.path.to_string_lossy().into_owned());
    let exe = std::env::current_exe().ok().map_or_else(|| "tarn".to_string(), |p| p.to_string_lossy().into_owned());
    let server = if m.transport == "http" {
        let token = if masked { "••••••••" } else { m.token.as_str() };
        serde_json::json!({ "url": url(v), "headers": { "Authorization": format!("Bearer {token}") } })
    } else {
        serde_json::json!({ "command": exe, "args": ["mcp", "--folder", path] })
    };
    serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": { "tarn": server } })).unwrap_or_default()
}

fn url(v: V) -> String {
    format!("http://127.0.0.1:{}/mcp", v.s.settings().mcp.port)
}

pub fn mcp(v: V) -> El {
    let p = v.p;
    let s = v.s;
    let m = &s.settings().mcp;
    let mut c = col().key("mcp-set").w_full().child(row_(
        v,
        "mcp-on",
        "MCP server",
        Some(&crate::md::pretty("Lets AI apps that speak the Model Context Protocol, such as Claude Desktop or Cursor, work with the notes in this folder.")),
        switch(v, "mcp-switch", m.enabled, "MCP server", |s, _| {
            let e = s.settings().mcp.enabled;
            s.settings_mut().mcp.enabled = !e;
        }),
    ));
    if !m.enabled {
        return c;
    }
    let http = m.transport == "http";
    let tr = |id: &'static str, l: &str| seg(l, m.transport == id, move |s, _| s.settings_mut().mcp.transport = id.into());
    c = c.child(row_(
        v,
        "transport",
        "Transport",
        Some("With stdio, the AI app starts Tarn's helper itself. HTTP serves a local endpoint on this computer."),
        settings_seg_literal(v, "tr-seg", vec![tr("stdio", "stdio"), tr("http", "HTTP")]),
    ));
    if http {
        let port = m.port.clone();
        let token = m.token.clone();
        let grid = col()
            .key("http")
            .w_full()
            .gap(space::PX_16)
            .pb(space::PX_16)
            .child(
                row()
                    .key("http-top")
                    .w_full()
                    .gap(space::PX_12)
                    .child(col().key("port").w(112.0).gap(space::PX_8).child(label("Port", styles::control_medium(), p.ink2)).child(literal_field(v, "mcp-port", "Port", port, "", false, false, f32::INFINITY, |s, t| {
                        let digits: String = t.chars().filter(|c| c.is_ascii_digit()).take(5).collect();
                        s.settings_mut().mcp.port = digits;
                    })))
                    .child(
                        col().key("addr").grow(1.0).min_w(0.0).gap(space::PX_8).child(label("Address", styles::control_medium(), p.ink2)).child(
                            mono_box(p, "addr-box", url(v), false),
                        ),
                    ),
            )
            .child(
                col()
                    .key("token")
                    .w_full()
                    .gap(space::PX_8)
                    .child(
                        row()
                            .key("token-head")
                            .w_full()
                            .gap(8.0)
                            .justify_between()
                            .child(label("Access token", styles::control_medium(), p.ink2))
                            .child(label("sent as a Bearer header", styles::small(), p.mute).mt(super::baseline_shift(styles::control_medium(), styles::small()))),
                    )
                    .child(
                        row()
                            .key("token-row")
                            .w_full()
                            .gap(8.0)
                            .child(secret_display(v, "token-box", "mcp-token", &token))
                            .child(Button::outline(p, "regen", "Regenerate").on_press(|s, _| {
                                s.settings_mut().mcp.token = new_token();
                                s.fields.remove("mcp-token");
                            })),
                    ),
            );
        c = c.child(grid);
    }
    let access = |id: &'static str, l: &str| {
        seg(l, (if m.access == "write" { "write" } else { "read" }) == id, move |s, _| {
            let mcp = &mut s.settings_mut().mcp;
            mcp.access = id.into();
            if id == "write" {
                mcp.confirm = false;
            }
        })
    };
    c = c.child(row_(v, "access", "Access", Some("Read only turns off every tool that changes files."), settings_seg(v, "access-seg", vec![access("read", "Read only"), access("write", "Read & write")])));

    let ro = m.access != "write";
    let mut tools = col().key("tools").w_full().mt(8.0);
    let mut n_on = 0;
    for (id, desc, write) in MCP_TOOLS {
        let avail = !(write && ro);
        let on = avail && m.tools.get(id).copied().unwrap_or(false);
        if on {
            n_on += 1;
        }
        let bx = checkbox_box(p, on);
        let row_key = format!("tool-{id}");
        let mut r = row()
            .key(row_key.clone())
            .w_full()
            .gap(space::GAP_GROUP)
            .px(space::PX_8)
            .mx(-space::PX_8)
            .py(space::PX_8)
            .radius(radius::CONTROL)
            .center_y()
            .opacity(if avail { 1.0 } else { state::DISABLED_BORDERED })
            .role("checkbox")
            .checked(on)
            .label(id)
            .control(move |s: &mut App, _: &mut Tx| {
                if avail {
                    let cur = s.settings().mcp.tools.get(id).copied().unwrap_or(false);
                    s.settings_mut().mcp.tools.insert(id.into(), !cur);
                }
            })
            .child(bx)
            .child(label(id, literal(scale::MONO_SM), p.ink).w(128.0))
            .child(text(desc).font(super::styles::control()).color(p.ink2).grow(1.0).shrink().min_w(0.0).truncate());
        if write {
            r = r.child(tag_badge(p, "writes"));
        }
        if avail {
            r = Highlight::chrome(p, Zone::Chrome).key(row_key).apply(r);
        }
        tools = tools.child(r);
    }
    c = c.child(block(v, "tools-block", "Tools", Some("What connected apps are allowed to call.")).pb(space::PX_10).child(tools));

    let hidden = &m.hidden;
    let mut folders = row().key("mcp-folders").w_full().flex_wrap().gap(space::GAP_FIELD).mt(space::PX_12);
    let mut list = vec![(String::new(), "root notes".to_string())];
    list.extend(s.folder_list().into_iter().map(|f| (f.clone(), format!("{f}/"))));
    for (i, (val, lbl)) in list.into_iter().enumerate() {
        let on = !hidden.contains(&val);
        folders = folders.child(
            choice_pill(p, format!("mf-{i}"), lbl.clone(), on, false, move |s: &mut App, _: &mut Tx| {
                let h = &mut s.settings_mut().mcp.hidden;
                if let Some(k) = h.iter().position(|x| *x == val) {
                    h.remove(k);
                } else {
                    h.push(val.clone());
                }
            })
            .child({
                let mut t = rune::rich(lbl.clone(), Vec::new()).font(literal(scale::MONO_SM)).color(if on { p.acc } else { p.mute });
                if !on {
                    t = t.strike(0, lbl.len(), Some(p.mute));
                }
                t
            }),
        );
    }
    c = c.child(block(v, "visible", "Folders apps can see", Some("Hidden folders don't show up in listings or search results.")).child(folders));
    if !ro {
        c = c.child(block(
            v,
            "confirm-note",
            "Write behavior",
            Some("Direct edits enabled · Interactive approval prompts are not available in this version."),
        ));
    }
    let revealed = s.reveal.contains("mcp-token");
    let cfg = config_json_with(v, !revealed);
    let cfg_copy = config_json(v);
    let copied = s.mcp_copied;
    let http_err = http && s.mcp_http_error.is_some();
    let status = if http {
        match &s.mcp_http_error {
            Some(e) => e.clone(),
            None => {
                let tail = match &s.mcp_last_activity {
                    Some((tool, ts)) => format!("last call {tool} ({})", crate::sync::app::ago(*ts)),
                    None => "waiting for a client".to_string(),
                };
                format!("ready on 127.0.0.1:{} · {n_on} {} · {tail}", m.port, if n_on == 1 { "tool" } else { "tools" })
            }
        }
    } else {
        format!("ready on stdio · {n_on} {} · waiting for a client", if n_on == 1 { "tool" } else { "tools" })
    };
    let retry_btn = http_err.then(|| {
        Button::outline(p, "mcp-retry", "Retry").sm().on_press(|s, _| s.retry_mcp_http())
    });
    c.child(
        col()
            .key("client")
            .w_full()
            .pt(16.0)
            .pb(4.0)
            .border_sides([border::HAIRLINE, 0.0, 0.0, 0.0], p.line)
            .border_layout()
            .child(
                row()
                    .key("client-head")
                    .w_full()
                    .gap(space::PX_12)
                    .center_y()
                    .justify_between()
                    .child(col().key("text").min_w(0.0).child(label("Client configuration", styles::row_title(), p.ink)).child(super::settings::desc_text(v, "Paste this into the AI app's MCP settings.")))
                    .child(Button::outline(p, "copy", if copied { "Copied" } else { "Copy" }).on_press(move |s, tx| {
                        tx.copy(cfg_copy.clone());
                        s.mcp_copied = true;
                        tx.wake_after(std::time::Duration::from_millis(1600));
                        s.mcp_copied_at = Some(std::time::Instant::now());
                    })),
            )
            .child(el().key("cfg").w_full().mt(space::PX_12).radius(radius::FIELD).fill(p.code).scroll_x().child(text(cfg).font(styles::mono_code(scale::MONO_SM, styles::mono_line(scale::MONO_SM))).color(p.ink2).py(space::PX_12).px(space::PX_12)))
            .child(
                row()
                    .key("mcp-status")
                    .w_full()
                    .gap(space::GAP_CONTROL)
                    .mt(space::PX_12)
                    .center_y()
                    .child(status_dot(if http_err { p.err } else { p.acc }))
                    .child(text(status).font(styles::control().lh(17.0)).color(if http_err { super::styles::error_ink(p) } else { p.mute }).wrap().grow(1.0).shrink().min_w(0.0))
                    .children(retry_btn),
            ),
    )
}
