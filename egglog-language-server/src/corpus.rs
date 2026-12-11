//! The egglog programs in the tree-sitter corpus (`tree-sitter-egglog/test/corpus`),
//! for tests that need real-world sources.

use std::path::{Path, PathBuf};

/// `(name, source)` of every corpus entry.
pub fn programs() -> Vec<(String, String)> {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, out);
            } else {
                out.push(path);
            }
        }
    }

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tree-sitter-egglog/test/corpus");
    let mut files = Vec::new();
    collect(&dir, &mut files);
    files.sort();

    let programs: Vec<_> = files
        .iter()
        .flat_map(|f| entries(&std::fs::read_to_string(f).unwrap()))
        .collect();
    assert!(
        !programs.is_empty(),
        "no corpus entries in {}",
        dir.display()
    );
    programs
}

fn is_rule(line: &str, c: char) -> bool {
    line.len() >= 3 && line.chars().all(|x| x == c)
}

/// Splits a corpus file into `(name, source)` entries, dropping the expected trees.
fn entries(text: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    let mut entries = Vec::new();
    let mut i = 0;
    while i + 2 < lines.len() {
        if is_rule(lines[i], '=') && is_rule(lines[i + 2], '=') {
            let source: Vec<&str> = lines[i + 3..]
                .iter()
                .take_while(|l| !is_rule(l, '-'))
                .copied()
                .collect();
            let source = source.join("\n").trim_matches('\n').to_string() + "\n";
            entries.push((lines[i + 1].to_string(), source));
            i += 3;
        } else {
            i += 1;
        }
    }
    entries
}

#[test]
fn splits_entries() {
    let text = "===\na\n===\n\n(run 1)\n\n---\n\n(source_file)\n\n===\nb\n===\n\n(x)\n(y)\n\n---\n\n(source_file)\n";
    assert_eq!(
        entries(text),
        [
            ("a".to_string(), "(run 1)\n".to_string()),
            ("b".to_string(), "(x)\n(y)\n".to_string()),
        ]
    );
}
