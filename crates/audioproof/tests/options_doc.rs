//! docs/options.md and the help text name the same commands and the same options.
//!
//! The page has a section `### COMMAND` for every command, with a table whose first column holds the options.
//! This test fails when the page or the help text of a command names an option that the other does not.
#![cfg(feature = "cli")]

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_audioproof");

fn help(args: &[&str]) -> String {
    let o = Command::new(BIN)
        .args(args)
        .output()
        .expect("start audioproof");
    assert!(o.status.success(), "{args:?}");
    String::from_utf8(o.stdout).unwrap()
}

/// Every `--name` in `text` (two dashes, then lower-case letters, digits and dashes).
fn long_options(text: &str) -> BTreeSet<String> {
    let b = text.as_bytes();
    let mut found = BTreeSet::new();
    let mut i = 0;
    while i + 2 < b.len() {
        let starts = b[i] == b'-' && b[i + 1] == b'-' && b[i + 2].is_ascii_lowercase();
        let boundary = i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'-');
        if starts && boundary {
            let mut end = i + 2;
            while end < b.len()
                && (b[end].is_ascii_lowercase() || b[end].is_ascii_digit() || b[end] == b'-')
            {
                end += 1;
            }
            found.insert(text[i..end].trim_end_matches('-').to_string());
            i = end;
        } else {
            i += 1;
        }
    }
    found
}

/// The options a help text defines: the lines after `Options:` that start with a dash, up to the description.
fn help_options(text: &str) -> BTreeSet<String> {
    text.lines()
        .skip_while(|l| *l != "Options:")
        .map(str::trim_start)
        .filter(|l| l.starts_with('-'))
        .flat_map(|l| long_options(l.split("  ").next().unwrap_or("")))
        .collect()
}

/// The commands of `audioproof --help`: the first word of each line between `Commands:` and `Options:`.
fn commands(top: &str) -> BTreeSet<String> {
    top.lines()
        .skip_while(|l| *l != "Commands:")
        .skip(1)
        .take_while(|l| *l != "Options:")
        .filter_map(|l| l.split_whitespace().next())
        .filter(|c| *c != "help")
        .map(str::to_string)
        .collect()
}

/// The options of each `### COMMAND` section of the page: the first cell of every table row.
fn page_options(page: &str) -> BTreeMap<String, BTreeSet<String>> {
    let mut out = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in page.lines() {
        if let Some(h) = line.strip_prefix("### ") {
            current = Some(h.trim().to_string());
            out.insert(h.trim().to_string(), BTreeSet::new());
        } else if line.starts_with("## ") {
            current = None;
        } else if let (Some(c), true) = (&current, line.starts_with("| `")) {
            let row = line.replace("\\|", "/");
            let cell = row.split('|').nth(1).unwrap_or("");
            out.get_mut(c).unwrap().extend(long_options(cell));
        }
    }
    out
}

#[test]
fn options_page_and_help_name_the_same_commands_and_options() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/options.md");
    let page = std::fs::read_to_string(&path).expect("docs/options.md");
    let in_page = page_options(&page);
    let in_help = commands(&help(&["--help"]));
    assert!(
        in_help.len() >= 20,
        "commands not found in --help: {in_help:?}"
    );
    let page_commands: BTreeSet<String> = in_page.keys().cloned().collect();
    assert_eq!(
        page_commands, in_help,
        "the `###` sections of docs/options.md and the commands of --help differ"
    );

    // Every command has these two; the page says so once.
    let everywhere = ["--help", "--stats"];
    let mut problems = Vec::new();
    for c in &in_help {
        let mut want = help_options(&help(&[c, "--help"]));
        let mut got = in_page[c].clone();
        for e in everywhere {
            want.remove(e);
            got.remove(e);
        }
        for o in want.difference(&got) {
            problems.push(format!("{c}: {o} is in --help but not in docs/options.md"));
        }
        for o in got.difference(&want) {
            problems.push(format!("{c}: {o} is in docs/options.md but not in --help"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
