//! What the toolkit's rules look like in source: every colour, size and font comes from the theme
//! (`[PRES-060]`, spec 10 §8), and a widget has no way to reach the sim (§3.8).
//!
//! Tags: PRES-060.

use std::fs;
use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// `file:line: text` of each code line in `dirs` that `bad` calls out. A `#[cfg(test)]` block counts.
fn scan(dirs: &[&str], allow: &[&str], bad: impl Fn(&str) -> bool) -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for dir in dirs {
        sources(&root.join(dir), &mut files);
    }
    assert!(!files.is_empty(), "the scan found no source");
    let mut found = Vec::new();
    for file in files {
        if allow.iter().any(|name| file.ends_with(name)) {
            continue;
        }
        let text = fs::read_to_string(&file).expect("read source");
        for (at, line) in text.lines().enumerate() {
            let code = line.trim_start();
            if !code.starts_with("//") && bad(code) {
                found.push(format!("{}:{}: {code}", file.display(), at + 1));
            }
        }
    }
    found
}

/// A colour, size or font written where the theme should have been asked.
fn names_a_literal_look(code: &str) -> bool {
    const NAMED: [&str; 8] = [
        "Srgba",
        "LinearRgba",
        "palettes::",
        "font_size",
        "TextFont {",
        "TextFont::",
        "Text::new",
        "TextColor(Color",
    ];
    NAMED.iter().any(|name| code.contains(name))
        || names_colour_type(code)
        || has_literal_size(code)
}

/// `Color::WHITE`, though not `BorderColor::all(theme::BORDER)`, which is what the theme is for.
fn names_colour_type(code: &str) -> bool {
    code.match_indices("Color::")
        .any(|(at, _)| !code[..at].ends_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// `px(16)`, `Val::Px(16.0)`, `GridTrack::px(40.0)`, or `percent` is fine: only pixels are the theme's.
fn has_literal_size(code: &str) -> bool {
    ["px(", "Px("].iter().any(|call| {
        code.match_indices(call).any(|(at, _)| {
            code[at + call.len()..]
                .chars()
                .next()
                .is_some_and(|first| first.is_ascii_digit() && !is_zero(&code[at + call.len()..]))
        })
    })
}

/// `px(0)` is no size at all, and an unset edge says so in every theme.
fn is_zero(rest: &str) -> bool {
    let number: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    number.chars().all(|c| c == '0' || c == '.')
}

// [PRES-060] Spec 10 §8's grep test, grown to the sizes and fonts the requirement also names.
#[test]
fn the_look_comes_only_from_the_theme() {
    let found = scan(&["src", "examples"], &["ui/theme.rs"], names_a_literal_look);
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}

// The fence has teeth: what it is there to refuse, it refuses.
#[test]
fn the_fence_catches_what_it_is_for() {
    for line in [
        "BackgroundColor(Color::srgb(1.0, 0.0, 0.0))",
        "BorderColor::all(Color::WHITE)",
        "use bevy::color::palettes::css::RED;",
        "font_size: 20.0,",
        "left: px(16),",
        "left: Val::Px(16.0),",
        "commands.spawn(Text::new(\"hi\"));",
    ] {
        assert!(names_a_literal_look(line), "{line}");
    }
    for line in [
        "left: px(0),",
        "left: px(theme::SPACE_M),",
        "width: percent(100),",
        "BackgroundColor(theme::PANEL)",
        "BorderColor::all(theme::BORDER)",
    ] {
        assert!(!names_a_literal_look(line), "{line}");
    }
}

// Spec 10 §3.8: a widget issues no `Command`. Nothing under `ui/` can name the sim's door.
#[test]
fn a_widget_cannot_reach_the_sim() {
    let found = scan(&["src/ui"], &[], |code| {
        ["idle_sim", "Session", "Intent", ".apply("]
            .iter()
            .any(|name| code.contains(name))
    });
    assert!(found.is_empty(), "\n{}", found.join("\n"));
}
