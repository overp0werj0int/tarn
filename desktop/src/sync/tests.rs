use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use super::*;

type Objects = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// A small S3 server for tests. It checks the signature of each request the way S3 does, from
/// the path and headers it received, then keeps the objects of one bucket in memory.
fn s3_server(secret: &'static str) -> (String, Objects) {
    s3_server_failing(secret, 0)
}

/// `s3_server` that answers 504 to every `fail_every`-th request (0 never, 1 always), as a
/// gateway in front of a busy store does.
fn s3_server_failing(secret: &'static str, fail_every: usize) -> (String, Objects) {
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    use std::io::{BufRead, BufReader, Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let objects: Objects = Arc::default();
    let o2 = objects.clone();
    std::thread::spawn(move || {
        for stream in l.incoming().flatten() {
            let objects = o2.clone();
            let count = count.clone();
            std::thread::spawn(move || {
                let mut w = stream.try_clone().unwrap();
                let mut r = BufReader::new(stream);
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 {
                        return;
                    }
                    let mut parts = line.split_whitespace();
                    let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
                    let mut headers = BTreeMap::new();
                    loop {
                        let mut h = String::new();
                        r.read_line(&mut h).unwrap();
                        let h = h.trim_end();
                        if h.is_empty() {
                            break;
                        }
                        let (k, v) = h.split_once(':').unwrap();
                        headers.insert(k.trim().to_lowercase(), v.trim().to_string());
                    }
                    let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
                    let mut body = vec![0u8; len];
                    r.read_exact(&mut body).unwrap();
                    let h = |k: &str| headers.get(k).cloned().unwrap_or_default();
                    let auth = h("authorization");
                    let date = h("x-amz-date");
                    let region = auth.split("Credential=").nth(1).and_then(|c| c.split('/').nth(2)).unwrap_or("").to_string();
                    let signed = [("host", h("host")), ("x-amz-content-sha256", h("x-amz-content-sha256")), ("x-amz-date", date.clone())];
                    let s = sign::SigV4 { access: "test", secret, region: &region, service: "s3" };
                    let want = s.authorization(&method, &path, "", &signed, &h("x-amz-content-sha256"), &date, &date[..8.min(date.len())]);
                    let n = count.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    let (code, out): (u16, Vec<u8>) = if fail_every > 0 && n % fail_every == 0 {
                        (504, b"<html><body><h1>504 Gateway Time-out</h1></body></html>".to_vec())
                    } else if auth != want || h("x-amz-content-sha256") != sign::sha256_hex(&body) {
                        (403, b"<Error><Code>SignatureDoesNotMatch</Code></Error>".to_vec())
                    } else if !path.starts_with("/notes/") {
                        (404, b"<Error><Code>NoSuchBucket</Code></Error>".to_vec())
                    } else {
                        let mut o = objects.lock().unwrap();
                        match method.as_str() {
                            "GET" => o.get(&path).map_or((404, b"<Error><Code>NoSuchKey</Code></Error>".to_vec()), |b| (200, b.clone())),
                            "PUT" => {
                                o.insert(path.clone(), body);
                                (200, Vec::new())
                            }
                            "DELETE" => {
                                o.remove(&path);
                                (204, Vec::new())
                            }
                            _ => (405, Vec::new()),
                        }
                    };
                    let head = format!("HTTP/1.1 {code} X\r\nContent-Length: {}\r\n\r\n", out.len());
                    if w.write_all(head.as_bytes()).and_then(|_| w.write_all(&out)).is_err() {
                        return;
                    }
                }
            });
        }
    });
    (url, objects)
}

fn custom(endpoint: &str, bucket: &str, secret: &str, encrypt: bool) -> Remote {
    let mut cfg = BTreeMap::new();
    for (k, v) in [("endpoint", endpoint), ("bucket", bucket), ("accessKey", "test"), ("secretKey", secret), ("addressing", "path"), ("region", "eu-north-1")] {
        cfg.insert(k.to_string(), v.to_string());
    }
    Remote { provider: "custom".into(), cfg, prefix: clean_prefix("tarn/Field Notes"), encrypt, pass: "a long enough passphrase".into() }
}


/// Two app windows, each with its own notes folder, sync through the S3 test server: the first
/// sync uploads, the second device gets the note, an edit comes back, and an edit made during a
/// sync is kept beside the remote text.
#[test]
fn two_apps_sync_through_s3() {
    use rune::{Env, Runtime};
    let _env = crate::scroll_tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("tarn-appsync-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // SAFETY: the ENV lock keeps other tests that read these variables out.
    unsafe {
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CONFIG_HOME", dir.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
    }
    let (url, _) = s3_server("testsecret");
    let open = |name: &str, notes: &[(&str, &str)]| {
        let root = dir.join(name);
        std::fs::create_dir_all(&root).unwrap();
        for (p, t) in notes {
            std::fs::write(root.join(p), t).unwrap();
        }
        let mut rt = Runtime::new(crate::app::init(), crate::ui::view, (1280.0, 800.0), Env { system_dark: false, scale: 1.0 });
        rt.poll = Some(|s: &mut crate::app::App, t, tx| s.poll(t, tx));
        let remote = custom(&url, "notes", "testsecret", false);
        rt.update(move |s, tx| {
            let key = root.to_string_lossy().into_owned();
            s.open_vault(root, tx);
            let sy = &mut s.persist.settings.sync;
            sy.provider = "custom".into();
            sy.cfg.insert("custom".into(), remote.cfg.clone());
            // Two notes folders with other names share one remote folder only when told to.
            sy.folders.insert(key, "tarn/apps/".into());
            sy.when = "manual".into();
            sy.connected = true;
        });
        rt
    };
    // Runs frames until the sync that `start` begins has finished.
    let sync = |rt: &mut Runtime<crate::app::App>| {
        rt.update(|s, _| s.sync_now());
        for _ in 0..1000 {
            rt.frame(1.0 / 60.0);
            let mut busy = true;
            rt.update_if(|s, _| {
                busy = s.sync.busy();
                false
            });
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let mut err = None;
        rt.update_if(|s, _| {
            err = s.sync.error.clone();
            s.writer.wait(std::time::Duration::from_secs(5));
            false
        });
        assert_eq!(err, None);
    };
    let text = |rt: &mut Runtime<crate::app::App>, p: &str| {
        let mut out = None;
        let p = p.to_string();
        rt.update_if(|s, _| {
            out = s.files().get(&p).cloned();
            false
        });
        out
    };
    let mut laptop = open("laptop", &[("Plan.md", "# Plan")]);
    sync(&mut laptop);
    let mut phone = open("phone", &[]);
    sync(&mut phone);
    assert_eq!(text(&mut phone, "Plan.md").as_deref(), Some("# Plan"));
    assert_eq!(std::fs::read_to_string(dir.join("phone/Plan.md")).unwrap(), "# Plan");

    // An edit on the phone, saved the way the editor saves, reaches the laptop.
    phone.update(|s, _| {
        s.vault.as_mut().unwrap().put("Plan.md".into(), "# Plan\n\nfrom the phone".into());
        s.disk_sync.mark_dirty("Plan.md");
    });
    sync(&mut phone);
    sync(&mut laptop);
    assert_eq!(text(&mut laptop, "Plan.md").as_deref(), Some("# Plan\n\nfrom the phone"));

    // The laptop gets a newer remote text, but the note changed here after the sync read it:
    // the note keeps the local text and the remote text comes in as a conflict copy.
    laptop.update(|s, _| {
        s.vault.as_mut().unwrap().put("Plan.md".into(), "typed during the sync".into());
        let out = super::Outcome {
            pulls: vec![super::Pull { path: "Plan.md".into(), text: "remote".into(), seen: Some(sign::sha256_hex(b"# Plan\n\nfrom the phone")), device: "phone".into() }],
            ..Default::default()
        };
        s.apply_sync(out);
    });
    assert_eq!(text(&mut laptop, "Plan.md").as_deref(), Some("typed during the sync"));
    assert_eq!(text(&mut laptop, "Plan (conflict phone).md").as_deref(), Some("remote"));
    drop((laptop, phone));
    let _ = std::fs::remove_dir_all(&dir);
}

