// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 MusiThang <viktor.laszlo92@protonmail.com>

//! The documentation's links, followed: every page a page points at exists,
//! every `#anchor` is a heading there, and no page of the guide is left where
//! nothing links to it. The addresses of our own pages that the programs, the
//! service file and the issue forms carry are followed the same way.
//!
//! Tests only. A renamed page or heading breaks its readers silently: the
//! link still looks like a link.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

/// Where our own files are on GitHub, as a page or as raw text.
const OURS: [&str; 2] = [
    "https://github.com/musithang/sdrtop/blob/main/",
    "https://raw.githubusercontent.com/musithang/sdrtop/main/",
];

fn root() -> PathBuf {
    tidy(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

/// `path` without its `.` and `..`, by its spelling alone.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

/// Every file under `dir` with one of these endings.
fn files(dir: &Path, endings: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, endings, out);
        } else if endings.iter().any(|e| path.to_string_lossy().ends_with(e)) {
            out.push(path);
        }
    }
}

/// The text of a page that is prose: fenced blocks and code spans blanked,
/// since a link in an example is not a link.
fn prose(page: &str) -> String {
    let mut fenced = false;
    let mut out = String::new();
    for line in page.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced {
            for (i, piece) in line.split('`').enumerate() {
                out.push_str(if i % 2 == 0 { piece } else { "x" });
            }
        }
        out.push('\n');
    }
    out
}

/// What follows each `open` up to the first `close`.
fn between<'a>(text: &'a str, open: &str, close: char) -> Vec<&'a str> {
    text.match_indices(open)
        .filter_map(|(at, _)| {
            let rest = &text[at + open.len()..];
            rest.find(close).map(|end| &rest[..end])
        })
        .collect()
}

/// Every target a page links to, in Markdown or in HTML.
fn targets(page: &str) -> Vec<String> {
    let text = prose(page);
    let mut found = between(&text, "](", ')');
    for attribute in ["href=\"", "src=\"", "srcset=\""] {
        found.extend(between(&text, attribute, '"'));
    }
    found.into_iter().map(str::to_string).collect()
}

/// A heading's anchor, made the way GitHub makes it.
fn slug(heading: &str) -> String {
    // A link in a heading counts by its text alone.
    let mut text = heading.trim().to_string();
    while let Some(at) = text.find("](") {
        let Some(end) = text[at..].find(')') else {
            break;
        };
        text.replace_range(at..=at + end, "");
    }
    text.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

/// Every anchor of a page: its headings, a repeated one numbered, and the
/// ones set by hand.
fn anchors(page: &str) -> BTreeSet<String> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = BTreeSet::new();
    let mut fenced = false;
    for line in page.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let depth = line.chars().take_while(|c| *c == '#').count();
        if fenced || !(1..=6).contains(&depth) || !line[depth..].starts_with(' ') {
            continue;
        }
        let name = slug(&line[depth..]);
        let times = seen.entry(name.clone()).or_default();
        out.insert(match *times {
            0 => name,
            n => format!("{name}-{n}"),
        });
        *times += 1;
    }
    for id in between(page, "<a id=\"", '"') {
        out.insert(id.to_string());
    }
    out
}

/// The file a target names and its anchor; `None` for the rest of the web.
fn resolve(from: &Path, target: &str) -> Option<(PathBuf, Option<String>)> {
    let (path, anchor) = match target.split_once('#') {
        Some((path, anchor)) => (path, Some(anchor.to_string())),
        None => (target, None),
    };
    let file = if let Some(ours) = OURS.iter().find_map(|o| path.strip_prefix(o)) {
        root().join(ours)
    } else if path.contains("://") || path.starts_with("mailto:") {
        return None;
    } else if path.is_empty() {
        from.to_path_buf()
    } else {
        from.parent().expect("a file has a folder").join(path)
    };
    Some((tidy(&file), anchor))
}

/// What is wrong with a link, if anything.
fn fault(from: &Path, target: &str) -> Option<String> {
    let (file, anchor) = resolve(from, target)?;
    if !file.exists() {
        return Some("no such file".into());
    }
    let anchor = anchor?;
    if file.extension().is_none_or(|e| e != "md") {
        return None;
    }
    let page = std::fs::read_to_string(&file).expect("a page");
    (!anchors(&page).contains(&anchor)).then(|| "no such heading".into())
}

/// The pages whose links are followed: the root's, the guide's, Monas's own,
/// the research's and the crates'.
fn pages() -> Vec<PathBuf> {
    let root = root();
    let mut out: Vec<PathBuf> = std::fs::read_dir(&root)
        .expect("the repository")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "md"))
        .collect();
    for dir in ["user_docs", "monas", "research", "crates", ".github"] {
        files(&root.join(dir), &[".md"], &mut out);
    }
    out
}

fn shown(path: &Path) -> String {
    path.strip_prefix(root())
        .unwrap_or(path)
        .display()
        .to_string()
}

#[test]
fn every_link_in_the_docs_lands_somewhere() {
    let mut wrong = Vec::new();
    let mut followed = 0;
    for page in pages() {
        let text = std::fs::read_to_string(&page).expect("a page");
        for target in targets(&text) {
            followed += 1;
            if let Some(why) = fault(&page, &target) {
                wrong.push(format!("{}: {target}: {why}", shown(&page)));
            }
        }
    }
    assert!(followed > 500, "only {followed} links were found");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The addresses inside the programs and the packaging: a `--help` that
/// sends its reader to a page that is gone is worse than one that sends them
/// nowhere.
#[test]
fn every_address_of_our_own_pages_in_the_code_lands_somewhere() {
    let mut sources = Vec::new();
    for dir in ["crates", "packaging", ".github"] {
        files(
            &root().join(dir),
            &[".rs", ".sh", ".service", ".yml", ".yaml"],
            &mut sources,
        );
    }
    let mut wrong = Vec::new();
    let mut followed = 0;
    for source in sources {
        if source.ends_with(file!().rsplit('/').next().expect("a name")) {
            continue;
        }
        let text = std::fs::read_to_string(&source).expect("a source file");
        for ours in OURS {
            for (at, _) in text.match_indices(ours) {
                let target: String = text[at..]
                    .chars()
                    .take_while(|c| !c.is_whitespace() && !"\"')>`|,;".contains(*c))
                    .collect();
                followed += 1;
                if let Some(why) = fault(&source, target.trim_end_matches('.')) {
                    wrong.push(format!("{}: {target}: {why}", shown(&source)));
                }
            }
        }
    }
    assert!(followed > 5, "only {followed} addresses were found");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Whether a page is only a signpost: left at an address that published
/// versions and other sites still send people to, pointing at the page that
/// moved.
fn signpost(page: &Path) -> bool {
    std::fs::read_to_string(page).is_ok_and(|text| text.contains("This signpost is here for old"))
}

/// A page nothing links to is a page nobody reads. A signpost is the other
/// way round: it is for links we cannot change, and none of ours goes there.
#[test]
fn every_page_of_the_guide_can_be_reached_from_the_front_page() {
    let mut reached = BTreeSet::new();
    let mut next = vec![root().join("README.md")];
    while let Some(page) = next.pop() {
        if !reached.insert(page.clone()) {
            continue;
        }
        let text = std::fs::read_to_string(&page).expect("a page");
        for target in targets(&text) {
            if let Some((file, _)) = resolve(&page, &target) {
                if file.extension().is_some_and(|e| e == "md") && file.exists() {
                    next.push(file);
                }
            }
        }
    }
    let mut guide = Vec::new();
    files(&root().join("user_docs"), &[".md"], &mut guide);
    assert!(guide.len() > 40, "the guide was not found");
    let (signposts, guide): (Vec<_>, Vec<_>) = guide.iter().partition(|p| signpost(p));
    let lost: Vec<String> = guide
        .iter()
        .filter(|p| !reached.contains(**p))
        .map(|p| shown(p))
        .collect();
    assert!(lost.is_empty(), "nothing links to {lost:?}");
    let detours: Vec<String> = signposts
        .iter()
        .filter(|p| reached.contains(**p))
        .map(|p| shown(p))
        .collect();
    assert!(detours.is_empty(), "link past the signposts {detours:?}");
}

#[test]
fn an_anchor_is_made_as_github_makes_it() {
    for (heading, anchor) in [
        ("The menu", "the-menu"),
        ("Hops *(focus `b`)*", "hops-focus-b"),
        (
            "FM MPX · Demod · *Signal quality (`Receiver 4`)*",
            "fm-mpx--demod--signal-quality-receiver-4",
        ),
        ("What's in [the box](box.md)?", "whats-in-the-box"),
    ] {
        assert_eq!(slug(heading), anchor);
    }
    let twice = anchors("# One\n## Two\n```\n# not one\n```\n## Two\n");
    assert_eq!(
        twice.iter().map(String::as_str).collect::<Vec<_>>(),
        ["one", "two", "two-1"]
    );
}

#[test]
fn a_broken_link_is_told_from_a_whole_one() {
    let page = root().join("user_docs/README.md");
    assert_eq!(fault(&page, "keys.md#general"), None);
    assert_eq!(fault(&page, "https://example.org/nowhere.md"), None);
    assert_eq!(fault(&page, "kyes.md").as_deref(), Some("no such file"));
    assert_eq!(
        fault(&page, "keys.md#generally").as_deref(),
        Some("no such heading")
    );
    let ours = format!("{}user_docs/kyes.md", OURS[0]);
    assert_eq!(fault(&page, &ours).as_deref(), Some("no such file"));
    // An example in a page is not a link.
    assert!(targets("`[a](b.md)`\n```\n[c](d.md)\n```\n").is_empty());
}
