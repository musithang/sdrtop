// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The API reference, `user_docs/api.md` and the pages under
//! `user_docs/monas/api/`, generated from the source and held to it.
//!
//! A reference typed by hand is the one that drifts (POLICY rule 7), so this
//! reads what the API is made of instead: the routes from the router's
//! `.route(` lines, what each serves from its handler's doc comment and
//! return type, every type it returns from its struct or enum and the doc
//! comments on its fields, the commands from `Command`, the events from
//! `Event`. The test renders it and fails if a file differs; run it with
//! `MONAS_WRITE_API=1` to write them anew. A second test serialises a
//! snapshot and holds its keys to the fields documented, so a rename or a
//! flatten serde does cannot slip past the parser.
//!
//! The parser reads Rust as rustfmt writes it: a `pub struct` or `pub enum`
//! opening on one line, a field to a line, the closing brace in the first
//! column. That is the shape of every file it reads, and a test breaks if a
//! type it needs goes missing.
//!
//! `api.md` has the conventions, every route and where each type is. A type
//! is described on the page of the routes that serve it, the first page that
//! reaches it, so a new one finds its place by itself; a route no page takes
//! fails the test.

mod promise;

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// One field of a struct or a struct variant.
#[derive(Clone, Debug)]
struct Field {
    name: String,
    ty: String,
    doc: String,
    flatten: bool,
}

#[derive(Clone, Debug)]
struct Variant {
    /// As serde writes it.
    name: String,
    doc: String,
    fields: Vec<Field>,
}

#[derive(Clone, Debug)]
enum Shape {
    Struct(Vec<Field>),
    Enum {
        tag: Option<String>,
        variants: Vec<Variant>,
    },
}

#[derive(Clone, Debug)]
struct Item {
    module: String,
    name: String,
    doc: String,
    shape: Shape,
}

/// `CamelCase` as serde's `snake_case` writes it.
fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// Doc comment lines as one line of Markdown: rustdoc's links turned into
/// plain code.
fn doc_text(lines: &[String]) -> String {
    let joined = lines
        .iter()
        .map(|l| l.trim())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    let mut out = String::new();
    let mut rest = joined.as_str();
    while let Some(at) = rest.find("[`") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let Some(end) = after.find("`]") else {
            out.push_str(&rest[at..]);
            rest = "";
            break;
        };
        out.push_str(&after[..end + 1]);
        rest = &after[end + 2..];
        // `[`x`](path)` and `[`x`][path]`: the target goes too.
        for (open, close) in [('(', ')'), ('[', ']')] {
            if rest.starts_with(open) {
                if let Some(e) = rest.find(close) {
                    rest = &rest[e + 1..];
                }
            }
        }
    }
    out.push_str(rest);
    out
}

/// A `pub name: Type,` line, or a `name: Type` inside a one-line variant.
fn field_of(text: &str, doc: &[String], flatten: bool) -> Option<Field> {
    let text = text.trim().trim_end_matches(',');
    let text = text.strip_prefix("pub ").unwrap_or(text);
    let (name, ty) = text.split_once(':')?;
    let name = name.trim();
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return None;
    }
    Some(Field {
        name: name.to_string(),
        ty: ty.trim().to_string(),
        doc: doc_text(doc),
        flatten,
    })
}

/// Fields written on one line: `a: u64, b: String`.
fn inline_fields(text: &str) -> Vec<Field> {
    let mut out = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in text.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.extend(field_of(&text[start..i], &[], false));
                start = i + 1;
            }
            _ => {}
        }
    }
    out.extend(field_of(&text[start..], &[], false));
    out
}

/// Every `pub struct` and `pub enum` in `src`, outside its tests.
fn parse(module: &str, src: &str) -> Vec<Item> {
    let src = src.split("\n#[cfg(test)]\nmod tests").next().unwrap_or(src);
    let lines: Vec<&str> = src.lines().collect();
    let mut items = Vec::new();
    let mut doc: Vec<String> = Vec::new();
    let mut tag: Option<String> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(d) = line.strip_prefix("///") {
            doc.push(d.strip_prefix(' ').unwrap_or(d).to_string());
            i += 1;
            continue;
        }
        if line.starts_with("#[") {
            if let Some(t) = line.split("tag = \"").nth(1) {
                tag = t.split('"').next().map(str::to_string);
            }
            i += 1;
            continue;
        }
        let header = |kw: &str| {
            line.strip_prefix(kw)
                .filter(|_| line.ends_with('{'))
                .map(|rest| {
                    rest.trim_end_matches('{')
                        .split(['<', ' '])
                        .next()
                        .unwrap_or("")
                        .to_string()
                })
        };
        if let Some(name) = header("pub struct ") {
            let mut fields = Vec::new();
            let mut fdoc: Vec<String> = Vec::new();
            let mut flatten = false;
            // A field serde skips is never served.
            let mut skip = false;
            i += 1;
            while i < lines.len() && lines[i] != "}" {
                let l = lines[i].trim();
                if let Some(d) = l.strip_prefix("///") {
                    fdoc.push(d.strip_prefix(' ').unwrap_or(d).to_string());
                } else if l.starts_with("#[") {
                    flatten |= l.contains("flatten");
                    skip |= l == "#[serde(skip)]";
                } else if l.starts_with("pub ") {
                    if !std::mem::take(&mut skip) {
                        fields.extend(field_of(l, &fdoc, flatten));
                    }
                    fdoc.clear();
                    flatten = false;
                } else {
                    fdoc.clear();
                }
                i += 1;
            }
            items.push(Item {
                module: module.to_string(),
                name,
                doc: doc_text(&doc),
                shape: Shape::Struct(fields),
            });
        } else if let Some(name) = header("pub enum ") {
            let mut variants = Vec::new();
            let mut vdoc: Vec<String> = Vec::new();
            i += 1;
            while i < lines.len() && lines[i] != "}" {
                let raw = lines[i];
                let l = raw.trim();
                if let Some(d) = l.strip_prefix("///") {
                    vdoc.push(d.strip_prefix(' ').unwrap_or(d).to_string());
                    i += 1;
                    continue;
                }
                if l.starts_with("#[")
                    || l.is_empty()
                    || !raw.starts_with("    ")
                    || raw.starts_with("     ")
                {
                    i += 1;
                    continue;
                }
                let vname: String = l.chars().take_while(|c| c.is_alphanumeric()).collect();
                let rest = l[vname.len()..].trim();
                let fields = if let Some(body) = rest.strip_prefix('{') {
                    if let Some(inner) = body.trim().strip_suffix("},") {
                        inline_fields(inner)
                    } else {
                        // Its fields, one to a line, to the closing brace.
                        let mut fs = Vec::new();
                        let mut fdoc: Vec<String> = Vec::new();
                        let mut flatten = false;
                        i += 1;
                        while i < lines.len() && !lines[i].trim().starts_with('}') {
                            let fl = lines[i].trim();
                            if let Some(d) = fl.strip_prefix("///") {
                                fdoc.push(d.strip_prefix(' ').unwrap_or(d).to_string());
                            } else if fl.starts_with("#[") {
                                flatten |= fl.contains("flatten");
                            } else {
                                fs.extend(field_of(fl, &fdoc, flatten));
                                fdoc.clear();
                                flatten = false;
                            }
                            i += 1;
                        }
                        fs
                    }
                } else {
                    Vec::new()
                };
                if !vname.is_empty() {
                    variants.push(Variant {
                        name: snake(&vname),
                        doc: doc_text(&vdoc),
                        fields,
                    });
                }
                vdoc.clear();
                i += 1;
            }
            items.push(Item {
                module: module.to_string(),
                name,
                doc: doc_text(&doc),
                shape: Shape::Enum {
                    tag: tag.take(),
                    variants,
                },
            });
        }
        doc.clear();
        tag = None;
        i += 1;
    }
    items
}

/// The parsed types, and how to find one from a reference to it.
struct Types {
    items: Vec<Item>,
    /// `(module, name)` to the module a `use super::<module>::<name>` brings
    /// it from.
    imports: Vec<(String, String, String)>,
}

/// The names a file takes from its sibling modules: `use super::net::Sigma;`
/// and `use super::{net::Sigma, ...}`'s plain form.
fn imports(module: &str, src: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in src.lines() {
        let Some(rest) = line.trim().strip_prefix("use super::") else {
            continue;
        };
        let rest = rest.trim_end_matches(';');
        let Some((from, names)) = rest.split_once("::") else {
            continue;
        };
        for name in names.trim_matches(['{', '}']).split(',') {
            let name = name.trim();
            if !name.is_empty() {
                out.push((module.to_string(), name.to_string(), from.to_string()));
            }
        }
    }
    out
}

impl Types {
    fn load() -> Types {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
        let view = format!("{root}/monas/src/engine/view");
        let mut files: Vec<(String, String)> = std::fs::read_dir(&view)
            .expect("the view's sources")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "rs"))
            .map(|p| {
                let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
                let module = if stem == "mod" {
                    "view".to_string()
                } else {
                    stem
                };
                (module, p.to_string_lossy().into_owned())
            })
            .collect();
        files.sort();
        files.push((
            "testimony".into(),
            format!("{root}/monas/src/engine/testimony.rs"),
        ));
        files.push((
            "command".into(),
            format!("{root}/monas/src/engine/command.rs"),
        ));
        files.push((
            "events".into(),
            format!("{root}/monas/src/engine/events.rs"),
        ));
        files.push(("log".into(), format!("{root}/monas/src/state/log.rs")));
        // A carrier, as the doppler command and `[doppler]` take it.
        files.push((
            "doppler_settings".into(),
            format!("{root}/monas/src/signal/doppler/settings.rs"),
        ));
        // What listening takes, as its commands write it.
        files.push((
            "listen_settings".into(),
            format!("{root}/monas/src/signal/listen/settings.rs"),
        ));
        // The floor's setting, as the floor command takes it.
        files.push((
            "floor_settings".into(),
            format!("{root}/monas/src/signal/floor/settings.rs"),
        ));
        // How the listener follows a watched band, as the follow command
        // takes it.
        files.push((
            "watch_follow".into(),
            format!("{root}/monas-demod/src/watch/follow.rs"),
        ));
        files.push(("server".into(), format!("{root}/monasd/src/server.rs")));
        files.push((
            "record_files".into(),
            format!("{root}/monasd/src/record.rs"),
        ));
        let mut items = Vec::new();
        let mut uses = Vec::new();
        for (module, path) in files {
            let src = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            items.extend(parse(&module, &src));
            uses.extend(imports(&module, &src));
        }
        Types {
            items,
            imports: uses,
        }
    }

    /// The type a reference names, from `context`'s module: by its module
    /// where the path names one, else the same module's, else the only one
    /// by that name.
    fn find(&self, path: &str, context: &str) -> Option<&Item> {
        let segs: Vec<&str> = path.split("::").collect();
        let name = *segs.last()?;
        if segs.len() >= 2 {
            let module = segs[segs.len() - 2];
            if let Some(it) = self
                .items
                .iter()
                .find(|i| i.module == module && i.name == name)
            {
                return Some(it);
            }
        }
        if let Some(it) = self
            .items
            .iter()
            .find(|i| i.module == context && i.name == name)
        {
            return Some(it);
        }
        if let Some((_, _, from)) = self
            .imports
            .iter()
            .find(|(m, n, _)| m == context && n == name)
        {
            if let Some(it) = self
                .items
                .iter()
                .find(|i| &i.module == from && i.name == name)
            {
                return Some(it);
            }
        }
        let mut all = self.items.iter().filter(|i| i.name == name);
        let first = all.next()?;
        all.next().is_none().then_some(first)
    }

    /// Whether another type has this one's name, so its heading needs the
    /// module.
    fn ambiguous(&self, item: &Item) -> bool {
        self.items.iter().filter(|i| i.name == item.name).count() > 1
    }

    fn title(&self, item: &Item) -> String {
        if self.ambiguous(item) {
            format!("{}::{}", item.module, item.name)
        } else {
            item.name.clone()
        }
    }
}

/// GitHub's anchor for a heading.
fn slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

/// A type expression's head and its generic arguments, split at the top
/// level.
fn split_generic(ty: &str) -> (String, Vec<String>) {
    let Some(open) = ty.find('<') else {
        return (ty.to_string(), Vec::new());
    };
    let head = ty[..open].to_string();
    let inner = &ty[open + 1..ty.rfind('>').unwrap_or(ty.len())];
    let mut args = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for (i, c) in inner.char_indices() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                args.push(inner[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    args.push(inner[start..].trim().to_string());
    (head, args)
}

/// A type expression in words, the documented types linked; every type it
/// reaches pushed onto `queue`.
fn render(
    ty: &str,
    context: &str,
    types: &Types,
    queue: &mut VecDeque<(String, String)>,
) -> String {
    let ty = ty
        .trim()
        .trim_start_matches("&'static ")
        .trim_start_matches('&');
    if let Some(inner) = ty.strip_prefix('[').and_then(|t| t.strip_suffix(']')) {
        let (elem, n) = inner.rsplit_once(';').unwrap_or((inner, "?"));
        return format!("{} of {}", n.trim(), render(elem, context, types, queue));
    }
    let (head, args) = split_generic(ty);
    let last = head.rsplit("::").next().unwrap_or(&head);
    let arg = |i: usize, q: &mut VecDeque<(String, String)>| {
        args.get(i)
            .map(|a| render(a, context, types, q))
            .unwrap_or_default()
    };
    match last {
        "Option" => format!("{} or null", arg(0, queue)),
        "Vec" | "VecDeque" => format!("list of {}", arg(0, queue)),
        "Reading" => format!("{} or absent", arg(0, queue)),
        "Group" => format!("group of {}", arg(0, queue)),
        "Arc" | "Box" => arg(0, queue),
        "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" => "integer".into(),
        "f32" | "f64" => "number".into(),
        "bool" => "boolean".into(),
        "String" | "str" | "char" | "PathBuf" => "string".into(),
        _ => match types.find(&head, context) {
            // Described in a section of their own, not under Types.
            Some(it) if section_of(it).is_some() => {
                format!("[`{}`](#{})", it.name, section_of(it).unwrap_or_default())
            }
            Some(it) => {
                queue.push_back((it.module.clone(), it.name.clone()));
                let title = types.title(it);
                format!("[`{title}`](#{})", slug(&title))
            }
            None => format!("`{last}`"),
        },
    }
}

/// The section that describes `item`, for the types with one of their own.
fn section_of(item: &Item) -> Option<&'static str> {
    match (item.module.as_str(), item.name.as_str()) {
        ("command", "Command" | "Reply") => Some("commands"),
        ("events", "Event" | "Delivered") => Some("events"),
        ("testimony", "Testimony") => Some("conventions"),
        _ => None,
    }
}

/// One route: its method, path, what it serves, and what it returns.
struct Route {
    method: String,
    path: String,
    doc: String,
    returns: String,
}

/// The routes, from the router and their handlers.
fn routes(server: &str) -> Vec<Route> {
    let lines: Vec<&str> = server.lines().collect();
    let mut out = Vec::new();
    for l in &lines {
        let Some(rest) = l.trim().strip_prefix(".route(\"") else {
            continue;
        };
        let Some((path, rest)) = rest.split_once("\", ") else {
            continue;
        };
        let Some((method, rest)) = rest.split_once('(') else {
            continue;
        };
        let handler = rest.split(')').next().unwrap_or("").to_string();
        let at = lines
            .iter()
            .position(|x| x.starts_with(&format!("async fn {handler}(")))
            .unwrap_or_else(|| panic!("no handler {handler}"));
        let mut doc = Vec::new();
        let mut k = at;
        while k > 0 && lines[k - 1].starts_with("///") {
            k -= 1;
            doc.insert(0, lines[k].trim_start_matches("///").trim().to_string());
        }
        let mut signature = String::new();
        for x in &lines[at..] {
            signature.push_str(x.trim());
            signature.push(' ');
            if x.trim_end().ends_with('{') {
                break;
            }
        }
        let returns = signature
            .split("-> ")
            .nth(1)
            .map(|r| r.trim().trim_end_matches('{').trim().to_string())
            .unwrap_or_default();
        out.push(Route {
            method: method.to_uppercase(),
            path: path.to_string(),
            doc: doc_text(&doc),
            returns,
        });
    }
    out
}

/// The page the reader starts from, and where its folder of others is.
const HUB: &str = "api.md";
const FOLDER: &str = "monas/api/";

/// A page of the reference: its file, its title, what it says of itself, and
/// the routes it describes, each by how its path under `/v1/` begins.
struct Page {
    file: &'static str,
    title: &'static str,
    about: &'static str,
    routes: &'static [&'static str],
}

/// The page of the commands and the events.
const COMMANDS: &str = "commands.md";

const PAGES: [Page; 8] = [
    Page {
        file: "radio.md",
        title: "The radio, the spectrum and the recordings",
        about: "Whether the radio delivers, which one it is, the spectrum, and the files.",
        routes: &[
            "health",
            "radios",
            "config",
            "provenance",
            "spectrum",
            "recording",
            "recordings",
            "export",
        ],
    },
    Page {
        file: "snapshot.md",
        title: "The snapshot",
        about: "Everything the engine reads, in one answer, group by group.",
        routes: &["snapshot"],
    },
    Page {
        file: "decoders.md",
        title: "The decoders and the slow measurements",
        about: "The pager, the aircraft, Iridium, FT8, the doppler lab and the floor lab.",
        routes: &["pager", "adsb", "castaway", "ft8", "doppler", "floor"],
    },
    Page {
        file: "listen.md",
        title: "Listening",
        about: "What is listened to, and a band of channels watched whole.",
        routes: &["listen"],
    },
    Page {
        file: "listen-hf.md",
        title: "Listening to shortwave and the ham bands",
        about: "The broadcasters and the voices, band by band.",
        routes: &["listen/shortwave", "listen/ham"],
    },
    Page {
        file: "listen-vhf.md",
        title: "Listening to the airband and the weather radio",
        about: "An airport's frequencies, and NOAA Weather Radio's seven channels.",
        routes: &["listen/airband", "listen/noaa"],
    },
    Page {
        file: "net.md",
        title: "Bluetooth and Wi-Fi",
        about: "The 2.4 GHz band, its transmitters and their packets.",
        routes: &["net"],
    },
    Page {
        file: COMMANDS,
        title: "Commands and events",
        about: "Telling the radio what to do, and hearing what happened.",
        routes: &["command", "events"],
    },
];

const GENERATED: &str = "\
<!-- Generated from the source by crates/monasd/src/api_doc.rs. Do not edit:
     MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it anew. -->
";

const INTRO: &str = "\
This page is written by a test, from the code that serves the API: the
routes from the router, every field from the type it is serialised from,
each description from the comment above it in the source. If the two ever
disagree, the test fails before a release does. So everything here is true
of the version it came with, and a little dry, because I didn't write it.
[monasd](monas/monasd.md) is the page with the context, the token and examples.

Everything is under `http://ADDR/v1`, JSON in and out. Off loopback every
request carries `Authorization: Bearer TOKEN`.
";

const CONVENTIONS: &str = "\
## Conventions

**A reading** is `{\"value\": ...}` or `{\"absent\": \"why\"}`, never a bare
number: a figure the screen would dash arrives as the reason it is missing,
so no client can read it as zero. Written below as *X or absent*.

**A group** is a set of readings with its testimony beside them: the
object has a `testimony` key, and the group's own fields at the same level.
Written below as *group of X*.

**`?since=N`** on a list leaves out the entries numbered `N` and below, so a
client that polls is sent each entry once.

**`null`** is a field that has nothing to say for this entry, for the reason
its description gives: a message with no locator, a stage with no measured
dB here, a header that could not be read.

**What you can lean on.** A test holds each release to what the one before it
answered: a field keeps its name and its type, and a command keeps working as
it was sent. New fields, commands and names for a value do appear, so skip what
you don't know. If something has to break, the changelog says so.
";

/// The page that describes a route: the one naming the longest beginning of
/// its path, so a screen's own page wins over its family's.
fn page_of(path: &str) -> &'static Page {
    let path = path.trim_start_matches("/v1/");
    PAGES
        .iter()
        .flat_map(|page| page.routes.iter().map(move |r| (r.len(), page, *r)))
        .filter(|(_, _, r)| {
            path.strip_prefix(r)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .max_by_key(|(len, ..)| *len)
        .map(|(_, page, _)| page)
        .unwrap_or_else(|| panic!("no page of the reference takes /v1/{path}"))
}

/// What a route returns, in words, its types queued to be described.
fn returned(r: &Route, types: &Types, queue: &mut VecDeque<(String, String)>) -> String {
    match r.path.as_str() {
        "/v1/command" | "/v1/recording" | "/v1/recording/stop" | "/v1/export" => {
            "[a reply](#commands)".to_string()
        }
        "/v1/recordings/{name}" => {
            "the recording's `.sigmf-meta`, as JSON; 404 for a name the folder does not hold"
                .to_string()
        }
        "/v1/castaway/satellites/{number}" => {
            let group = "crate::engine::view::Group<crate::engine::view::satellite::Satellite>";
            format!(
                "{}; 404 for a number no satellite can have",
                render(group, "server", types, queue)
            )
        }
        "/v1/events" => "[a WebSocket of events](#events)".to_string(),
        "/v1/config" => "the engine's blocks of the config, as JSON".to_string(),
        "/v1/provenance" => {
            "an object: `monas` (the version) and each header field by name, as text".to_string()
        }
        _ => {
            let ty = r
                .returns
                .strip_prefix("Json<")
                .and_then(|t| t.strip_suffix('>'));
            match ty {
                Some(t) => render(t, "server", types, queue),
                None => r.returns.clone(),
            }
        }
    }
}

/// The commands and the events, as their page opens with them.
fn commands_and_events(types: &Types, queue: &mut VecDeque<(String, String)>) -> String {
    let command = types.find("command::Command", "command").expect("Command");
    let reply = types.find("command::Reply", "command").expect("Reply");
    let mut out = String::from("\n## Commands\n\n");
    out.push_str(
        "`POST /v1/command` takes one command as JSON, named by its `command` field. \
         It is answered `200` with `{\"reply\": \"applied\", ...}` when it was done, \
         or `422` with `{\"reply\": \"refused\", \"reason\": ...}` when it was not, and \
         then nothing was changed.\n\n",
    );
    out.push_str(&enum_section(command, types, queue));
    out.push_str("\nThe reply:\n\n");
    out.push_str(&enum_section(reply, types, queue));

    let delivered = types
        .find("events::Delivered", "events")
        .expect("Delivered");
    let event = types.find("events::Event", "events").expect("Event");
    out.push_str("\n## Events\n\n");
    out.push_str(
        "`GET /v1/events` opens a WebSocket that sends one JSON message per event, \
         each as it is delivered to this client:\n\n",
    );
    out.push_str(&fields_table(delivered, types, queue));
    out.push_str("\nThe event, named by its `event` field:\n\n");
    out.push_str(&enum_section(event, types, queue));
    out
}

/// The headings of a page, down to the types'.
fn headings(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(|l| l.strip_prefix("## "))
}

/// The way from the page `from` to the page `to`, both under `user_docs/`.
fn way(from: &str, to: &str) -> String {
    match (from.strip_prefix(FOLDER), to.strip_prefix(FOLDER)) {
        (Some(_), Some(file)) => file.to_string(),
        (Some(_), None) => format!("../../{to}"),
        (None, _) => to.to_string(),
    }
}

/// The reference: every page's Markdown, by its path under `user_docs/`.
fn reference() -> BTreeMap<String, String> {
    let types = Types::load();
    let server = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/server.rs"))
        .expect("server.rs");
    let all = routes(&server);
    // The conventions and the commands' page describe these already.
    let mut done: BTreeSet<(String, String)> = [
        ("view", "Reading"),
        ("view", "Group"),
        ("testimony", "Testimony"),
        ("command", "Command"),
        ("command", "Reply"),
        ("events", "Event"),
        ("events", "Delivered"),
    ]
    .map(|(module, name)| (module.to_string(), name.to_string()))
    .into();

    let mut pages = BTreeMap::new();
    let mut routes_said = String::from("\n## Routes\n");
    let mut types_said = String::from(
        "\n## Types\n\nWhat the routes return, each type on the page of the routes that serve it.\n",
    );
    for page in &PAGES {
        let path = format!("{FOLDER}{}", page.file);
        let mut queue = VecDeque::new();
        routes_said.push_str(&format!(
            "\n### [{}]({path})\n\n| Route | What it serves | Returns |\n|---|---|---|\n",
            page.title
        ));
        for r in &all {
            if page_of(&r.path).file != page.file {
                continue;
            }
            routes_said.push_str(&format!(
                "| `{} {}` | {} | {} |\n",
                r.method,
                r.path,
                r.doc,
                returned(r, &types, &mut queue)
            ));
        }
        let mut out = format!(
            "# {}\n\n{GENERATED}\n← [The monasd API](../../{HUB})\n\n---\n\n{} The routes, and \
             what *absent*, *group* and `?since` mean, are on [the first page](../../{HUB}).\n",
            page.title, page.about
        );
        if page.file == COMMANDS {
            out.push_str(&commands_and_events(&types, &mut queue));
        }
        let mut here = Vec::new();
        while let Some(key) = queue.pop_front() {
            if !done.insert(key.clone()) {
                continue;
            }
            let item = types
                .items
                .iter()
                .find(|i| i.module == key.0 && i.name == key.1)
                .expect("a queued type");
            let title = types.title(item);
            out.push_str(&format!("\n## {title}\n\n"));
            here.push(format!("[`{title}`](#{})", slug(&title)));
            if !item.doc.is_empty() {
                out.push_str(&format!("{}\n\n", item.doc));
            }
            match &item.shape {
                Shape::Struct(_) => out.push_str(&fields_table(item, &types, &mut queue)),
                Shape::Enum { .. } => out.push_str(&enum_section(item, &types, &mut queue)),
            }
        }
        out.push_str(&format!("\n---\n\n← [The monasd API](../../{HUB})\n"));
        if !here.is_empty() {
            types_said.push_str(&format!(
                "\n**[{}]({path})**: {}\n",
                page.title,
                here.join(", ")
            ));
        }
        pages.insert(path, out);
    }

    let testimony = types
        .find("testimony::Testimony", "testimony")
        .expect("the Testimony type");
    let mut hub = format!(
        "# The monasd API\n\n{GENERATED}\n← [monasd](monas/monasd.md)\n\n---\n\n{INTRO}\n\
         **Contents:** [Conventions](#conventions) · [Routes](#routes) · [Types](#types) · \
         [Commands and events]({FOLDER}{COMMANDS})\n\n{CONVENTIONS}\n\
         **The testimony** of a group:\n\n"
    );
    hub.push_str(&fields_table(testimony, &types, &mut VecDeque::new()));
    hub.push_str(&routes_said);
    hub.push_str(&types_said);
    hub.push_str("\n---\n\n← [monasd](monas/monasd.md)\n");
    pages.insert(HUB.to_string(), hub);
    link_across(pages)
}

/// Every `](#anchor)` sent to the page its heading is on.
fn link_across(pages: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut home: BTreeMap<String, String> = BTreeMap::new();
    for (path, text) in &pages {
        for heading in headings(text) {
            home.insert(slug(heading), path.clone());
        }
    }
    pages
        .into_iter()
        .map(|(path, text)| {
            let mut parts = text.split("](#");
            let mut out = parts.next().unwrap_or_default().to_string();
            for part in parts {
                let anchor = part.split(')').next().unwrap_or_default();
                let to = home
                    .get(anchor)
                    .unwrap_or_else(|| panic!("{path} links to #{anchor}, which is no heading"));
                out.push_str("](");
                if *to != path {
                    out.push_str(&way(&path, to));
                }
                out.push('#');
                out.push_str(part);
            }
            (path, out)
        })
        .collect()
}

fn fields_table(item: &Item, types: &Types, queue: &mut VecDeque<(String, String)>) -> String {
    let Shape::Struct(fields) = &item.shape else {
        return String::new();
    };
    let mut out = String::from("| Field | Type | |\n|---|---|---|\n");
    for f in fields {
        let ty = render(&f.ty, &item.module, types, queue);
        if f.flatten {
            out.push_str(&format!(
                "| *(its fields, at this level)* | {ty} | {} |\n",
                f.doc
            ));
        } else {
            out.push_str(&format!("| `{}` | {ty} | {} |\n", f.name, f.doc));
        }
    }
    out
}

fn enum_section(item: &Item, types: &Types, queue: &mut VecDeque<(String, String)>) -> String {
    let Shape::Enum { tag, variants } = &item.shape else {
        return String::new();
    };
    let mut out = String::new();
    match tag {
        Some(tag) => {
            out.push_str("| Name | Fields | |\n|---|---|---|\n");
            for v in variants {
                let fields = v
                    .fields
                    .iter()
                    .map(|f| {
                        let ty = render(&f.ty, &item.module, types, queue);
                        if f.flatten {
                            format!("*(the fields of)* {ty}")
                        } else {
                            format!("`{}`: {ty}", f.name)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("<br>");
                out.push_str(&format!(
                    "| `\"{tag}\": \"{}\"` | {fields} | {} |\n",
                    v.name, v.doc
                ));
            }
        }
        None => {
            out.push_str("One of: ");
            out.push_str(
                &variants
                    .iter()
                    .map(|v| format!("`\"{}\"`", v.name))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push_str(".\n");
        }
    }
    out
}

/// The keys a value of `ty` serialises with, where the parsed types can say:
/// a struct's fields, a flattened field's own, a reading's `value` or
/// `absent`.
fn keys_of(ty: &str, context: &str, types: &Types) -> Option<BTreeSet<String>> {
    let (head, args) = split_generic(ty.trim());
    let last = head.rsplit("::").next().unwrap_or(&head);
    if last == "Reading" {
        return None;
    }
    if last == "Group" {
        let mut keys: BTreeSet<String> = ["testimony".to_string()].into();
        let inner = args.first()?;
        let (ih, _) = split_generic(inner);
        if ih.rsplit("::").next() == Some("Reading") {
            return None;
        }
        keys.extend(keys_of(inner, context, types)?);
        return Some(keys);
    }
    let item = types.find(&head, context)?;
    let Shape::Struct(fields) = &item.shape else {
        return None;
    };
    let mut keys = BTreeSet::new();
    for f in fields {
        if f.flatten {
            keys.extend(keys_of(&f.ty, &item.module, types)?);
        } else {
            keys.insert(f.name.clone());
        }
    }
    Some(keys)
}

#[test]
fn api_reference_is_generated_from_the_source_and_current() {
    let pages = reference();
    let docs = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../user_docs"));
    if std::env::var_os("MONAS_WRITE_API").is_some() {
        std::fs::create_dir_all(docs.join(FOLDER)).expect("the reference's folder");
        for (path, text) in &pages {
            std::fs::write(docs.join(path), text).expect("write a page of the reference");
        }
    }
    for (path, text) in &pages {
        assert!(!text.contains('\u{2014}'), "an em dash in {path}");
        let on_disk = std::fs::read_to_string(docs.join(path)).unwrap_or_default();
        assert!(
            on_disk == *text,
            "user_docs/{path} is not what the source says; \
             MONAS_WRITE_API=1 cargo test -p monasd api_reference writes it"
        );
    }
    // A page left from an earlier split is not kept true by anything.
    for entry in std::fs::read_dir(docs.join(FOLDER)).expect("the reference's folder") {
        let name = entry.expect("an entry").file_name();
        let path = format!("{FOLDER}{}", name.to_string_lossy());
        assert!(pages.contains_key(&path), "nothing writes user_docs/{path}");
    }
}

/// Every route has a description, and every type a route returns was found
/// and documented.
#[test]
fn api_reference_every_route_says_what_it_serves() {
    let server =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/server.rs")).unwrap();
    let rs = routes(&server);
    assert!(rs.len() >= 19, "the routes were not found: {}", rs.len());
    for r in &rs {
        assert!(
            !r.doc.is_empty(),
            "{} {} has no description",
            r.method,
            r.path
        );
    }
    let pages = reference();
    for r in &rs {
        assert!(
            pages[HUB].contains(&format!("`{} {}`", r.method, r.path)),
            "{}",
            r.path
        );
    }
    // Every type a field names is found: a bare `Name` in a type column is
    // one the parser lost. (A link to no heading stops the rendering.)
    let mut rows = 0;
    for line in pages
        .values()
        .flat_map(|text| text.lines())
        .filter(|l| l.starts_with("| `") && !l.starts_with("| `GET ") && !l.starts_with("| `POST "))
    {
        rows += 1;
        let ty = line.split(" | ").nth(1).unwrap_or("");
        let bare = ty.split('`').skip(1).step_by(2).any(|t| {
            t.chars().next().is_some_and(char::is_uppercase) && !ty.contains(&format!("[`{t}`]"))
        });
        assert!(!bare, "an unresolved type in: {line}");
    }
    assert!(rows > 500, "only {rows} rows were checked");
}

/// A screen's route goes to the page that names it, not to its family's, and
/// a route no page names is an error rather than a gap in the reference.
#[test]
fn api_reference_finds_the_page_of_a_route() {
    assert_eq!(page_of("/v1/listen").file, "listen.md");
    assert_eq!(page_of("/v1/listen/recording/stop").file, "listen.md");
    assert_eq!(page_of("/v1/listen/ham").file, "listen-hf.md");
    assert_eq!(page_of("/v1/net/wifi/paths").file, "net.md");
    assert!(std::panic::catch_unwind(|| page_of("/v1/listening")).is_err());
}

/// No heading is on two pages, or a link to it could not say which.
#[test]
fn api_reference_has_each_heading_once() {
    let mut seen = BTreeSet::new();
    for (path, text) in reference() {
        for heading in headings(&text) {
            assert!(seen.insert(slug(heading)), "'{heading}' again, in {path}");
        }
    }
}

/// What a snapshot serialises to has exactly the keys the reference
/// documents, group by group: the parser read what serde writes.
#[test]
fn api_reference_documents_the_keys_serde_writes() {
    let types = Types::load();
    let m = monas::state::SdrMetrics::fixture().streaming();
    let json = serde_json::to_value(monas::engine::view::snapshot(
        &m,
        monas::engine::view::Clock::now(),
    ))
    .unwrap();
    let snapshot = types.find("view::Snapshot", "view").expect("Snapshot");
    let Shape::Struct(fields) = &snapshot.shape else {
        panic!("Snapshot is a struct");
    };
    let top: BTreeSet<String> = json.as_object().unwrap().keys().cloned().collect();
    let documented: BTreeSet<String> = fields.iter().map(|f| f.name.clone()).collect();
    assert_eq!(top, documented, "the snapshot's keys");
    let mut checked = 0;
    for f in fields {
        if let Some(want) = keys_of(&f.ty, "view", &types) {
            let got: BTreeSet<String> = json[&f.name]
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            assert_eq!(got, want, "the keys of {}", f.name);
            checked += 1;
        }
    }
    assert!(checked >= 8, "only {checked} groups were checked");
}
