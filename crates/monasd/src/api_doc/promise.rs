// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! What the last release's API answered, and that this one still does.
//!
//! The reference cannot hold this: it is written from the code, so a field
//! that goes missing goes missing from the page as well, and the two agree
//! perfectly about breaking every client. `promise.txt` is the API as it was
//! released, a path to a line, as a client sees it: the names in the JSON and
//! the kind of value at each, with no Rust type in it, so a type can be
//! renamed or split here and nobody outside notices.
//!
//! What may change: a new route, field, command or name for a value, and a
//! value that could be null and no longer is. A command may stop asking for a
//! field. Everything else fails, with the line that broke.
//!
//! `MONAS_PROMISE_API=1 cargo test -p monasd api_promise` adds what is new to
//! the file, and a release cannot be tested green without it. It never takes
//! a line out. A promise broken on purpose is deleted from the file by hand,
//! in the commit that breaks it, and goes in the changelog.
//!
//! It does not know a unit that changes under a name that stays. Most names
//! end in theirs (`_hz`, `_db`, `_ms`) for that reason.

use super::{routes, split_generic, Item, Shape, Types};
use std::collections::BTreeMap;

const FILE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/api_doc/promise.txt");

/// What the client sends, where the rules are the other way round.
const ASKED: &str = "POST /v1/command";

const OR_NULL: &str = " or null";

/// The API as a client sees it: each path, and the kind of value there.
type Seen = BTreeMap<String, String>;

struct Walk<'a> {
    types: &'a Types,
    seen: Seen,
    /// The types being described, so one that holds itself is an error and
    /// not a hang.
    inside: Vec<(String, String)>,
}

impl Walk<'_> {
    /// Puts the value of type `ty` at `path`; `null` is what to say of its
    /// being one. A `flat` value has no place of its own: its fields are its
    /// parent's.
    fn value(&mut self, ty: &str, context: &str, path: &str, null: &str, flat: bool) {
        let ty = ty
            .trim()
            .trim_start_matches("&'static ")
            .trim_start_matches('&');
        if let Some(inner) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
            let elem = inner.rsplit_once(';').map_or(inner, |(elem, _)| elem);
            self.put(path, "list", null, flat);
            return self.value(elem, context, &format!("{path}[]"), "", false);
        }
        let (head, args) = split_generic(ty);
        let last = head.rsplit("::").next().unwrap_or(&head);
        let arg = args.first().map(String::as_str).unwrap_or_default();
        match last {
            "Option" => self.value(arg, context, path, OR_NULL, flat),
            "Arc" | "Box" => self.value(arg, context, path, null, flat),
            "Vec" | "VecDeque" => {
                self.put(path, "list", null, flat);
                self.value(arg, context, &format!("{path}[]"), "", false);
            }
            "Reading" => {
                self.put(path, "reading", null, flat);
                self.value(arg, context, &format!("{path}.value"), "", false);
            }
            "Group" => {
                self.put(path, "object", null, flat);
                let testimony = format!("{path}.testimony");
                self.value("testimony::Testimony", "testimony", &testimony, "", false);
                self.value(arg, context, path, "", true);
            }
            "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" => {
                self.put(path, "integer", null, flat)
            }
            "f32" | "f64" => self.put(path, "number", null, flat),
            "bool" => self.put(path, "boolean", null, flat),
            "String" | "str" | "char" | "PathBuf" => self.put(path, "string", null, flat),
            _ => {
                let item = self
                    .types
                    .find(&head, context)
                    .unwrap_or_else(|| panic!("{path}: no type {ty} was read"));
                self.item(item, path, null, flat);
            }
        }
    }

    fn put(&mut self, path: &str, kind: &str, null: &str, flat: bool) {
        if !flat {
            self.seen.insert(path.to_string(), format!("{kind}{null}"));
        }
    }

    fn item(&mut self, item: &Item, path: &str, null: &str, flat: bool) {
        let key = (item.module.clone(), item.name.clone());
        assert!(!self.inside.contains(&key), "{path}: {key:?} holds itself");
        self.inside.push(key);
        match &item.shape {
            Shape::Struct(fields) => {
                self.put(path, "object", null, flat);
                for f in fields {
                    let at = format!("{path}.{}", f.name);
                    let at = if f.flatten { path } else { &at };
                    self.value(&f.ty, &item.module, at, "", f.flatten);
                }
            }
            Shape::Enum {
                tag: None,
                variants,
            } => {
                self.put(path, "string", null, flat);
                for v in variants {
                    self.put(&format!("{path} = {}", v.name), "a value", "", false);
                }
            }
            Shape::Enum {
                tag: Some(tag),
                variants,
            } => {
                self.put(path, "object", null, flat);
                for v in variants {
                    let one = format!("{path}{{{tag}={}}}", v.name);
                    self.put(&one, "a kind", "", false);
                    for f in &v.fields {
                        let at = format!("{one}.{}", f.name);
                        let at = if f.flatten { &one } else { &at };
                        self.value(&f.ty, &item.module, at, "", f.flatten);
                    }
                }
            }
        }
        self.inside.pop();
    }
}

/// The API as the source has it now.
fn seen_now() -> Seen {
    let types = Types::load();
    let server = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/server.rs"))
        .expect("server.rs");
    let mut walk = Walk {
        types: &types,
        seen: Seen::new(),
        inside: Vec::new(),
    };
    for r in routes(&server) {
        let path = format!("{} {}", r.method, r.path);
        match r
            .returns
            .strip_prefix("Json<")
            .and_then(|t| t.strip_suffix('>'))
        {
            Some(ty) if !ty.contains("Value") => walk.value(ty, "server", &path, "", false),
            _ => walk.put(&path, "a route", "", false),
        }
    }
    walk.value("command::Command", "command", ASKED, "", false);
    walk.value("command::Reply", "command", "a reply", "", false);
    walk.value("events::Delivered", "events", "an event", "", false);
    walk.seen
}

/// Each way `now` breaks a client of `was`, in words.
fn broken(was: &Seen, now: &Seen) -> Vec<String> {
    let mut out = Vec::new();
    for (path, kind) in was {
        let Some(new) = now.get(path) else {
            out.push(format!("gone: {path} ({kind})"));
            continue;
        };
        // An answer may stop being null; a question may start allowing it.
        let (wide, narrow) = if path.starts_with(ASKED) {
            (new, kind)
        } else {
            (kind, new)
        };
        if new != kind && *wide != format!("{narrow}{OR_NULL}") {
            out.push(format!("changed: {path} was {kind}, is {new}"));
        }
    }
    for (path, kind) in now.iter().filter(|(path, _)| path.starts_with(ASKED)) {
        let asked_before = path
            .rsplit_once('.')
            .is_some_and(|(of, _)| was.contains_key(of));
        if asked_before && !was.contains_key(path) && !kind.ends_with(OR_NULL) {
            out.push(format!("now required: {path} ({kind})"));
        }
    }
    out
}

fn read(text: &str) -> Seen {
    text.lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (path, kind) = l.split_once("  ").expect("a path, two spaces, a kind");
            (path.to_string(), kind.to_string())
        })
        .collect()
}

fn written(seen: &Seen) -> String {
    let mut out = String::from(
        "# The API as released, a path to a line. promise.rs says what may change, and\n\
         # MONAS_PROMISE_API=1 cargo test -p monasd api_promise adds what is new.\n",
    );
    for (path, kind) in seen {
        out.push_str(&format!("{path}  {kind}\n"));
    }
    out
}

#[test]
fn api_promise_is_kept() {
    let was = read(&std::fs::read_to_string(FILE).unwrap_or_default());
    let now = seen_now();
    let broken = broken(&was, &now);
    assert!(
        broken.is_empty(),
        "a client of the last release would break:\n  {}\n(meant? promise.rs says how)",
        broken.join("\n  ")
    );
    if std::env::var_os("MONAS_PROMISE_API").is_some() {
        std::fs::write(FILE, written(&now)).expect("write promise.txt");
    } else {
        assert!(was.len() > 1000, "only {} lines were promised", was.len());
        assert!(
            env!("CARGO_PKG_VERSION").contains('-') || was == now,
            "a release promises what it serves: \
             MONAS_PROMISE_API=1 cargo test -p monasd api_promise writes it down"
        );
    }
}

/// Each kind of break is seen, and what a client does not notice is not one.
#[test]
fn api_promise_tells_a_break_from_a_change() {
    let was = read(
        "GET /v1/x  object\n\
         GET /v1/x.hz  integer\n\
         GET /v1/x.db  number or null\n\
         GET /v1/x.kind = am  a value\n\
         POST /v1/command{command=tune}  a kind\n\
         POST /v1/command{command=tune}.hz  integer\n",
    );
    let breaks = |change: &dyn Fn(&mut Seen)| {
        let mut now = was.clone();
        change(&mut now);
        broken(&was, &now)
    };
    let set = |path: &'static str, kind: &'static str| {
        breaks(&|s| {
            s.insert(path.into(), kind.into());
        })
    };
    assert!(breaks(&|_| ()).is_empty());
    assert_eq!(
        breaks(&|s| {
            s.remove("GET /v1/x.hz");
        }),
        ["gone: GET /v1/x.hz (integer)"]
    );
    assert_eq!(breaks(&|s| s.retain(|k, _| !k.contains("= am"))).len(), 1);
    assert_eq!(set("GET /v1/x.hz", "string").len(), 1);
    assert_eq!(set("GET /v1/x.hz", "integer or null").len(), 1);
    assert_eq!(set("GET /v1/x.db", "number"), [""; 0]);
    assert_eq!(set("GET /v1/x.new", "number"), [""; 0]);

    let hz = "POST /v1/command{command=tune}.hz";
    assert_eq!(set(hz, "integer or null"), [""; 0]);
    assert_eq!(set(hz, "number").len(), 1);
    let new = "POST /v1/command{command=tune}.why";
    assert_eq!(set(new, "string or null"), [""; 0]);
    assert_eq!(
        set(new, "string"),
        ["now required: POST /v1/command{command=tune}.why (string)"]
    );
    // A whole new command may ask for what it likes.
    assert_eq!(
        breaks(&|s| {
            s.insert("POST /v1/command{command=jump}".into(), "a kind".into());
            s.insert("POST /v1/command{command=jump}.hz".into(), "integer".into());
        }),
        [""; 0]
    );
}

/// Holds `json` to what `seen` says is at `path`, counting the values.
fn hold(seen: &Seen, path: &str, json: &serde_json::Value, count: &mut usize) {
    let kind = seen
        .get(path)
        .unwrap_or_else(|| panic!("{path} is served and not promised"));
    *count += 1;
    if json.is_null() {
        assert!(kind.ends_with(OR_NULL), "{path} is null, promised {kind}");
        return;
    }
    let right = match kind.trim_end_matches(OR_NULL) {
        "object" => json.is_object(),
        "reading" => {
            if json["absent"].is_string() {
                return;
            }
            return hold(seen, &format!("{path}.value"), &json["value"], count);
        }
        "list" => json.is_array(),
        "integer" => json.is_u64() || json.is_i64(),
        "number" => json.is_number(),
        "boolean" => json.is_boolean(),
        "string" => json.is_string(),
        other => panic!("{path}: {other} says nothing of a value"),
    };
    assert!(right, "{path} is {json}, promised {kind}");
    for v in json.as_array().into_iter().flatten() {
        hold(seen, &format!("{path}[]"), v, count);
    }
    let named = format!("{path} = ");
    if seen.keys().any(|k| k.starts_with(&named)) {
        let value = format!("{named}{}", json.as_str().unwrap_or_default());
        assert!(seen.contains_key(&value), "{value} is not promised");
    }
    let Some(object) = json.as_object() else {
        return;
    };
    let field = format!("{path}.");
    // A group around one reading says `value` or `absent` beside its
    // testimony.
    let reading = object.contains_key("absent") && seen.contains_key(&format!("{path}.value"));
    for (key, v) in object {
        if !(reading && key == "absent") {
            hold(seen, &format!("{field}{key}"), v, count);
        }
    }
    for (k, kind) in seen.range(field.clone()..) {
        let Some(name) = k.strip_prefix(&field) else {
            break;
        };
        let own = !name.contains(['.', '[', '{', ' ']);
        assert!(
            !own || object.contains_key(name) || kind.ends_with(OR_NULL) || reading,
            "{k} is promised and not served"
        );
    }
}

/// The promise is read from the source; here it is held against what the
/// routes really send, so a rename serde does cannot hide in between.
#[tokio::test]
async fn api_promise_is_what_the_routes_send() {
    use crate::engine::testing::{engine_on, Bench};
    use tower::ServiceExt;

    let seen = seen_now();
    let (engine, _) = engine_on(Bench::new());
    let app = crate::server::router(crate::server::Access::loopback(engine));
    let mut asked = 0;
    let mut count = 0;
    for path in seen.keys().filter(|k| k.starts_with("GET ")) {
        let url = &path["GET ".len()..];
        if url.contains(['.', '[', '{', ' ']) || seen[path] == "a route" {
            continue;
        }
        let req = axum::http::Request::get(url)
            .body(axum::body::Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        if !res.status().is_success() {
            continue;
        }
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20)
            .await
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        hold(&seen, path, &json, &mut count);
        asked += 1;
    }
    assert!(asked >= 20, "only {asked} routes answered");

    // And a radio that hears something, for the figures behind the absences.
    let m = monas::state::SdrMetrics::fixture().streaming();
    let snapshot = monas::engine::view::snapshot(&m, monas::engine::view::Clock::now());
    let json = serde_json::to_value(snapshot).unwrap();
    hold(&seen, "GET /v1/snapshot", &json, &mut count);
    assert!(count > 300, "only {count} values were held to it");
}
