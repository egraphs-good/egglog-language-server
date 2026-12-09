use streaming_iterator::StreamingIterator;
use tower_lsp::lsp_types::*;
use tree_sitter::{Node, Parser, Point, Query, QueryCursor, Tree, TreeCursor};

use crate::position::LineIndex;

/// Tree-sitter patterns for top-level commands that define a type. `@name` captures its name.
const TYPE_DEFINITIONS: &[&str] = &[
    r#"(command "datatype" (ident) @name)"#,
    r#"(command "sort" (ident) @name)"#,
    r#"(command "datatype*" (subdatatype (ident) @name))"#,
];

/// Tree-sitter patterns for top-level commands that define a function, constructor,
/// global, or ruleset. `@name` captures its name.
const IDENT_DEFINITIONS: &[&str] = &[
    r#"(command "datatype" (variant (ident) @name))"#,
    r#"(command "datatype*" (subdatatype (variant (ident) @name)))"#,
    r#"(command "relation" (ident) @name)"#,
    r#"(command "function" (ident) @name)"#,
    r#"(command "constructor" (ident) @name)"#,
    r#"(command . (action "let" (ident) @name))"#,
    r#"(command "ruleset" (ident) @name)"#,
    r#"(command "unstable-combined-ruleset" name: (ident) @name)"#,
];

#[derive(Debug)]
pub struct SrcTree {
    src: String,
    // Must be always matched to `src`
    tree: Tree,
    // Must be always matched to `src`
    line_index: LineIndex,
}

impl SrcTree {
    pub fn new(src: String) -> Self {
        let language = tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE);
        let mut parser = Parser::new();
        parser
            .set_language(&language)
            .expect("Error loading egglog language");

        let tree = parser
            .parse(&src, None)
            // Not possible
            .expect("Error parsing egglog source");

        let line_index = LineIndex::new(&src);

        Self {
            src,
            tree,
            line_index,
        }
    }

    pub fn line_index(&self) -> &LineIndex {
        &self.line_index
    }

    /// LSP position of byte `offset`.
    pub fn lsp_position(&self, offset: usize) -> Position {
        self.line_index.position(&self.src, offset)
    }

    /// LSP range covering `node`.
    pub fn lsp_range(&self, node: Node) -> Range {
        Range {
            start: self.lsp_position(node.start_byte()),
            end: self.lsp_position(node.end_byte()),
        }
    }

    /// Tree-sitter point of an LSP position.
    pub fn ts_point(&self, pos: Position) -> Point {
        self.line_index
            .point(self.line_index.offset(&self.src, pos))
    }

    pub fn src(&self) -> &str {
        &self.src
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    fn query_names(&self, patterns: &[&str]) -> Vec<String> {
        patterns
            .iter()
            .flat_map(|pattern| {
                let query = Query::new(
                    &tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE),
                    pattern,
                )
                .unwrap();
                let mut cursor = QueryCursor::new();
                cursor
                    .matches(&query, self.tree.root_node(), self.src.as_bytes())
                    .map_deref(|m| {
                        m.captures()[0]
                            .node
                            .utf8_text(self.src.as_bytes())
                            .unwrap()
                            .to_string()
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    pub fn global_types(&self) -> Vec<String> {
        self.query_names(TYPE_DEFINITIONS)
    }

    // names for other than types
    pub fn global_idents(&self) -> Vec<String> {
        self.query_names(IDENT_DEFINITIONS)
    }

    pub fn globals_all(&self) -> Vec<String> {
        self.global_types()
            .into_iter()
            .chain(self.global_idents())
            .collect()
    }

    pub fn formatted(&self, tab_width: usize) -> String {
        let src = &self.src;
        let tree = &self.tree;
        let root_node = tree.root_node();

        let mut buf = String::new();
        let mut cursor = root_node.walk();

        {
            // FIXME: Many ad-hocs, I don't like this codes.
            use std::fmt::Write;

            let mut emptyline = true;
            let mut last_kind = "";
            let mut paren_level = 0;

            while cursor.goto_first_child() {}
            while cursor.node().kind() == "ws" {
                if !next_leaf(&mut cursor) {
                    break;
                }
            }

            loop {
                let n = cursor.node();
                let text = n.utf8_text(src.as_bytes()).unwrap();

                match text {
                    text if n.kind() == "lparen" => {
                        if last_kind == "lparen" {
                            write!(buf, "{}", text).unwrap();
                        } else if emptyline {
                            for _ in 0..tab_width * paren_level {
                                write!(buf, " ").unwrap();
                            }
                            write!(buf, "{}", text).unwrap();
                        } else if last_kind == "rparen" && paren_level == 0 {
                            writeln!(buf).unwrap();
                            write!(buf, "{}", text).unwrap();
                        } else {
                            write!(buf, " {}", text).unwrap();
                        }
                        emptyline = false;
                        paren_level += 1;
                    }
                    text if n.kind() == "rparen" => {
                        paren_level = paren_level.saturating_sub(1);
                        if emptyline {
                            for _ in 0..tab_width * paren_level {
                                write!(buf, " ").unwrap();
                            }
                        }
                        write!(buf, "{}", text).unwrap();
                        emptyline = false;
                    }
                    text if n.kind() == "comment" => {
                        if emptyline {
                            for _ in 0..tab_width * paren_level {
                                write!(buf, " ").unwrap();
                            }
                        } else {
                            write!(buf, " ").unwrap();
                        }
                        writeln!(buf, "{}", text).unwrap();
                        emptyline = true;
                    }
                    text if n.kind() == "ws" => {
                        let newlines = text.chars().filter(|&c| c == '\n').count();
                        let n = if emptyline { 1 } else { 0 };

                        for _ in n..newlines {
                            writeln!(buf).unwrap();
                            emptyline = true;
                        }

                        if !emptyline {
                            if !next_leaf(&mut cursor) {
                                break;
                            }
                            continue;
                        }
                    }
                    text => {
                        if last_kind == "lparen" {
                            write!(buf, "{}", text).unwrap();
                        } else {
                            if emptyline {
                                for _ in 0..tab_width * paren_level {
                                    write!(buf, " ").unwrap();
                                }
                            } else {
                                write!(buf, " ").unwrap();
                            }
                            write!(buf, "{}", text).unwrap();
                        }
                        emptyline = false;
                    }
                }

                last_kind = n.kind();
                if !next_leaf(&mut cursor) {
                    break;
                }
            }
        }

        while buf.ends_with('\n') {
            buf.pop();
        }
        buf.push('\n');

        buf
    }

    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let src = &self.src;
        let tree = &self.tree;
        let root_node = tree.root_node();

        let mut diagnostics = Vec::new();

        let mut stack = vec![root_node.walk()];

        // Fixme: Better traverse
        while let Some(mut cursor) = stack.pop() {
            let n = cursor.node();

            if n.is_error() || n.is_missing() || n.kind() == "top_parens" {
                let message = if n.has_error() && n.is_missing() {
                    n.to_sexp()
                        .trim_start_matches('(')
                        .trim_end_matches(')')
                        .to_string()
                } else {
                    let mut cursor = n.walk();
                    format!(
                        "Unexpected token(s) {}",
                        n.children(&mut cursor)
                            .filter_map(|n| n.utf8_text(src.as_bytes()).ok())
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                };
                diagnostics.push(Diagnostic {
                    range: self.lsp_range(n),
                    severity: Some(DiagnosticSeverity::ERROR),
                    message,
                    ..Default::default()
                });
            } else {
                for child in n.children(&mut cursor) {
                    stack.push(child.walk());
                }
            }
        }

        diagnostics
    }

    pub fn definition(&self, ident: &str) -> Option<Node<'_>> {
        if ident.contains('"') || ident.contains('\\') {
            return None;
        }

        for pattern in TYPE_DEFINITIONS.iter().chain(IDENT_DEFINITIONS) {
            // Wrap the pattern so the whole top-level command is captured as well.
            let query = Query::new(
                &tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE),
                &format!(
                    r#"((source_file ({}) @command) (#eq? @name "{}"))"#,
                    pattern
                        .strip_prefix('(')
                        .and_then(|p| p.strip_suffix(')'))
                        .unwrap(),
                    ident
                ),
            )
            .unwrap();
            let command_index = query.capture_index_for_name("command").unwrap();

            let mut cursor = QueryCursor::new();
            let found = cursor
                .matches(&query, self.tree.root_node(), self.src.as_bytes())
                .map_deref(|m| {
                    m.captures()
                        .iter()
                        .find(|c| c.index == command_index)
                        .map(|c| c.node)
                })
                .flatten()
                .next();

            if found.is_some() {
                return found;
            }
        }
        None
    }

    pub fn completion(&self, pos: Point) -> Vec<CompletionItem> {
        fn is_root_command(node: Node) -> bool {
            node.parent().map(|p| p.kind()) == Some("top_parens")
        }
        fn is_inner(mut node: Node, kind: &str) -> bool {
            loop {
                if node.kind() == kind {
                    return true;
                }
                if let Some(p) = node.parent() {
                    node = p;
                } else {
                    return false;
                }
            }
        }

        const BUILTIN_TYPES: &[&str] = &[
            "Unit",
            "bool",
            "i64",
            "f64",
            "String",
            "BigInt",
            "BigRat",
            "Map",
            "Set",
            "Vec",
            "MultiSet",
            "Pair",
            "UnstableFn",
        ];
        const BUILTIN: &[&str] = &[
            // Not a function but add here
            "=",
            // any sort
            "!=",
            "value-eq",
            "ordering-min",
            "ordering-max",
            // bool
            "not",
            "and",
            "or",
            "xor",
            "=>",
            // i64 / f64 / BigInt / BigRat
            "+",
            "-",
            "*",
            "/",
            "%",
            "^",
            "&",
            "|",
            "<<",
            ">>",
            "not-i64",
            "<",
            ">",
            "<=",
            ">=",
            "bool-=",
            "bool-<",
            "bool->",
            "bool-<=",
            "bool->=",
            "min",
            "max",
            "log2",
            "abs",
            "neg",
            "pow",
            "log",
            "exp",
            "sqrt",
            "cbrt",
            "floor",
            "ceil",
            "round",
            "to-f64",
            "to-i64",
            "to-string",
            // BigInt / BigRat
            "bigint",
            "bigrat",
            "numer",
            "denom",
            "bits",
            "not-Z",
            "from-string",
            // String
            "count-matches",
            "replace",
            // Map
            "map-empty",
            "map-insert",
            "map-get",
            "map-contains",
            "map-not-contains",
            "map-remove",
            "map-length",
            "map-of",
            // Set
            "set-of",
            "set-empty",
            "set-insert",
            "set-remove",
            "set-get",
            "set-contains",
            "set-not-contains",
            "set-union",
            "set-diff",
            "set-intersect",
            "set-length",
            // Vec
            "vec-of",
            "vec-empty",
            "vec-append",
            "vec-push",
            "vec-pop",
            "vec-get",
            "vec-set",
            "vec-remove",
            "vec-length",
            "vec-contains",
            "vec-not-contains",
            "vec-range",
            "vec-union",
            // MultiSet
            "multiset-of",
            "multiset-single",
            "multiset-insert",
            "multiset-remove",
            "multiset-contains",
            "multiset-not-contains",
            "multiset-count",
            "multiset-length",
            "multiset-pick",
            "multiset-pick-max",
            "multiset-sum",
            "multiset-subtract",
            "multiset-intersection",
            "multiset-reset-counts",
            // Pair
            "pair",
            "pair-first",
            "pair-second",
            // UnstableFn
            "unstable-fn",
            "unstable-app",
        ];

        let root = self.tree.root_node();

        let mut node = root.named_descendant_for_point_range(pos, pos).unwrap();

        if node.kind() == "rparen" {
            if let Some(p) = node.prev_sibling() {
                node = p;
            }
        }

        let option = match node.kind() {
            "attribute" => node.parent().filter(|p| p.kind() == "option"),
            "option" => Some(node),
            _ => None,
        };

        if let Some(option) = option {
            // Attributes
            let Some(owner) = option.parent() else {
                return Vec::new();
            };
            let owner_name = if owner.kind() == "variant" {
                "variant"
            } else {
                owner
                    .child(1)
                    .and_then(|n| n.utf8_text(self.src.as_bytes()).ok())
                    .unwrap_or("")
            };

            let attrs: &[&str] = match owner_name {
                "function" => &["merge", "no-merge", "unextractable"],
                "constructor" | "variant" => &["cost", "unextractable"],
                "rule" => &["ruleset", "name", "naive", "unsafe-seminaive", "no-decomp"],
                "rewrite" => &["when", "ruleset", "name", "subsume"],
                "birewrite" => &["when", "ruleset", "name"],
                "run" => &["until"],
                "print-function" => &["file", "mode"],
                "print-stats" => &["file"],
                _ => return Vec::new(),
            };

            attrs
                .iter()
                .map(|a| CompletionItem {
                    label: a.to_string(),
                    kind: Some(CompletionItemKind::FIELD),
                    ..Default::default()
                })
                .collect()
        } else if node.kind() == "type"
            || node.parent().map(|p| p.kind()) == Some("variant")
            || is_inner(node, "schema")
        {
            // complete types
            let global_types = self.global_types();

            global_types
                .iter()
                .map(|s| s.as_str())
                .chain(BUILTIN_TYPES.iter().copied())
                .map(|s| CompletionItem {
                    label: s.to_string(),
                    kind: Some(CompletionItemKind::CLASS),
                    ..Default::default()
                })
                .collect()
        } else if node.prev_sibling().is_some() {
            // Triggered by space
            // Completion global variables
            let globals = self.globals_all();
            globals
                .iter()
                .map(|s| s.as_str())
                .map(|s| CompletionItem {
                    label: s.to_string(),
                    kind: Some(CompletionItemKind::FUNCTION),
                    ..Default::default()
                })
                .collect()
        } else if is_root_command(node) {
            // Completion keywords
            const KEYWORDS: &[&str] = &[
                "sort",
                "datatype",
                "datatype*",
                "function",
                "constructor",
                "relation",
                "ruleset",
                "unstable-combined-ruleset",
                "rule",
                "rewrite",
                "birewrite",
                "run",
                "run-schedule",
                "extract",
                "check",
                "prove",
                "prove-exists",
                "push",
                "pop",
                "print-stats",
                "print-function",
                "print-size",
                "input",
                "output",
                "include",
                "fail",
                "let",
                "set",
                "delete",
                "subsume",
                "union",
                "panic",
            ];

            let globals = self.globals_all();

            KEYWORDS
                .iter()
                .map(|k| CompletionItem {
                    label: k.to_string(),
                    kind: Some(CompletionItemKind::KEYWORD),
                    ..Default::default()
                })
                .chain(globals.iter().map(|s| s.as_str()).map(|s| CompletionItem {
                    label: s.to_string(),
                    kind: Some(CompletionItemKind::FUNCTION),
                    ..Default::default()
                }))
                .collect()
        } else {
            let globals = self.globals_all();
            globals
                .iter()
                .map(|s| s.as_str())
                .chain(BUILTIN.iter().copied())
                .map(|s| CompletionItem {
                    label: s.to_string(),
                    kind: Some(CompletionItemKind::FUNCTION),
                    ..Default::default()
                })
                .chain(vec!["true", "false"].into_iter().map(|s| CompletionItem {
                    label: s.to_string(),
                    kind: Some(CompletionItemKind::VARIABLE),
                    ..Default::default()
                }))
                .collect()
        }
    }

    pub fn includes(&self) -> Vec<String> {
        let query = Query::new(
            &tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE),
            r#"(command "include" (string) @path)"#,
        )
        .unwrap();

        let mut cursor = QueryCursor::new();
        cursor
            .captures(&query, self.tree.root_node(), self.src.as_bytes())
            .map_deref(|(capture, _)| {
                capture.captures()[0]
                    .node
                    .utf8_text(self.src.as_bytes())
                    .unwrap()
                    .trim_start_matches('"')
                    .trim_end_matches('"')
                    .to_string()
            })
            .collect()
    }
}

fn next_leaf(cursor: &mut TreeCursor) -> bool {
    loop {
        if cursor.goto_next_sibling() {
            while cursor.goto_first_child() {}
            return true;
        }
        if cursor.goto_parent() {
            continue;
        }
        return false;
    }
}

#[test]
fn test_diagnostic() {
    fn has_error(src: &str) -> bool {
        let src_tree = SrcTree::new(src.to_string());

        !src_tree.diagnostics().is_empty()
    }

    assert!(has_error("()"));

    assert!(has_error("(sort)"));
    assert!(!has_error("(sort X)"));

    assert!(has_error("(constructor)"));
    assert!(has_error("(constructor x)"));
    assert!(!has_error("(constructor x () T)"));
    assert!(!has_error("(constructor x (i64) T :cost 3)"));

    assert!(has_error("(prove-exists)"));
    assert!(!has_error("(prove-exists Foo)"));
}

/// Every egglog program under the repository's `tests/` folder (copied from upstream
/// egglog) must parse without errors.
#[test]
fn test_egglog_files_parse() {
    fn collect(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                collect(&path, out);
            } else if path.extension().is_some_and(|e| e == "egg") {
                out.push(path);
            }
        }
    }

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests");
    let mut files = Vec::new();
    collect(&dir, &mut files);
    assert!(
        !files.is_empty(),
        "no .egg files found in {}",
        dir.display()
    );

    let failures = files
        .iter()
        .filter_map(|path| {
            let src_tree = SrcTree::new(std::fs::read_to_string(path).unwrap());
            let diagnostics = src_tree.diagnostics();
            (!diagnostics.is_empty()).then(|| {
                format!(
                    "{}: {}\n{}",
                    path.display(),
                    diagnostics
                        .iter()
                        .map(|d| format!(
                            "{}:{} {}",
                            d.range.start.line + 1,
                            d.range.start.character + 1,
                            d.message
                        ))
                        .collect::<Vec<_>>()
                        .join("; "),
                    src_tree.tree().root_node().to_sexp()
                )
            })
        })
        .collect::<Vec<_>>();

    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn test_definition() {
    fn def(src: &str, ident: &str) -> Option<String> {
        let src_tree = SrcTree::new(src.to_string());
        src_tree
            .definition(ident)
            .map(|n| n.utf8_text(src.as_bytes()).unwrap().to_string())
    }

    let src = r#"(datatype Math (Num i64))
(constructor Fib (i64) Math :cost 10)
(function f (i64) i64 :no-merge)
(relation edge (i64 i64))
(ruleset rs)
(unstable-combined-ruleset both rs)
(datatype* (Bool (True)) (sort BoolVec (Vec Bool)))
(let $x (Num 1))
(rule ((edge a b)) ((let y (Num a))))"#;

    assert_eq!(
        def(src, "Math").as_deref(),
        Some("(datatype Math (Num i64))")
    );
    assert_eq!(
        def(src, "Num").as_deref(),
        Some("(datatype Math (Num i64))")
    );
    assert_eq!(
        def(src, "Fib").as_deref(),
        Some("(constructor Fib (i64) Math :cost 10)")
    );
    assert_eq!(
        def(src, "f").as_deref(),
        Some("(function f (i64) i64 :no-merge)")
    );
    assert_eq!(
        def(src, "edge").as_deref(),
        Some("(relation edge (i64 i64))")
    );
    assert_eq!(def(src, "rs").as_deref(), Some("(ruleset rs)"));
    assert_eq!(
        def(src, "both").as_deref(),
        Some("(unstable-combined-ruleset both rs)")
    );
    assert!(def(src, "Bool").is_some());
    assert!(def(src, "True").is_some());
    assert!(def(src, "BoolVec").is_some());
    assert_eq!(def(src, "$x").as_deref(), Some("(let $x (Num 1))"));
    // Rule-local bindings are not global definitions.
    assert_eq!(def(src, "y"), None);
}

#[test]
fn test_format() {
    fn format(src: &str) -> String {
        let src_tree = SrcTree::new(src.to_string());

        src_tree.formatted(2)
    }

    assert_eq!(format("(  sort)"), "(sort)\n");
}

#[test]
fn test_completion() {
    fn complete(src: &str, pos: Point, label: &str) {
        let src_tree = SrcTree::new(src.to_string());

        src_tree
            .completion(pos)
            .into_iter()
            .find(|c| c.label == label)
            .unwrap_or_else(|| {
                panic!(
                    "{label:?} not offered at {pos:?} in {src:?}; tree: {}",
                    src_tree.tree().root_node().to_sexp()
                )
            });
    }
    fn root_command(src: &str, pos: Point) {
        complete(src, pos, "run");
    }
    fn complete_not(src: &str, pos: Point, label: &str) {
        let src_tree = SrcTree::new(src.to_string());

        assert!(src_tree
            .completion(pos)
            .into_iter()
            .find(|c| c.label == label)
            .is_none());
    }
    fn not_complete(src: &str, pos: Point) {
        let src_tree = SrcTree::new(src.to_string());

        assert!(src_tree.completion(pos).is_empty());
    }

    root_command("()", Point { row: 0, column: 1 });
    root_command("(let x 1)\n()", Point { row: 1, column: 1 });
    root_command("(let x 1)\n()\n(run 100)", Point { row: 1, column: 1 });
    complete("(run 100 :)", Point { row: 0, column: 10 }, "until");
    complete("(run 100 :un)", Point { row: 0, column: 12 }, "until");
    complete(
        "(function f () i64 :)",
        Point { row: 0, column: 20 },
        "no-merge",
    );
    complete(
        "(constructor C () T :)",
        Point { row: 0, column: 21 },
        "cost",
    );
    complete("(rule () () :)", Point { row: 0, column: 13 }, "naive");
    complete("(rewrite a b :)", Point { row: 0, column: 14 }, "subsume");
    complete(
        "(datatype A (X :))",
        Point { row: 0, column: 16 },
        "unextractable",
    );
    complete_not("(rewrite a b :)", Point { row: 0, column: 14 }, "cost");
    root_command("()", Point { row: 0, column: 1 });
    complete("()", Point { row: 0, column: 1 }, "constructor");
    complete_not("()", Point { row: 0, column: 1 }, "declare");
    complete("(datatype A (X ))", Point { row: 0, column: 14 }, "i64");
    complete(
        "(sort S)\n(datatype A (X ))",
        Point { row: 1, column: 14 },
        "S",
    );
    complete_not("(function A ())", Point { row: 0, column: 13 }, "+");
    not_complete("(function )", Point { row: 0, column: 10 });
}
