use std::collections::HashSet;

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

/// Tree-sitter patterns for definitions that can be used in call position.
const CALLABLE_DEFINITIONS: &[&str] = &[
    r#"(command "datatype" (variant (ident) @name))"#,
    r#"(command "datatype*" (subdatatype (variant (ident) @name)))"#,
    r#"(command "relation" (ident) @name)"#,
    r#"(command "function" (ident) @name)"#,
    r#"(command "constructor" (ident) @name)"#,
    r#"(command "primitive" (ident) @name)"#,
];

/// Tree-sitter patterns for identifiers that do not name a callee.
const NON_CALLABLE_IDENT_DEFINITIONS: &[&str] = &[
    r#"(command "let-scheduler" (ident) @name)"#,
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

    fn declarations(
        &self,
        patterns: impl IntoIterator<Item = &'static str>,
    ) -> Vec<(Node<'_>, Node<'_>)> {
        // Only root commands and the explicit bodies of wrappers share global
        // scope. Walk this scope once; Node::parent would rescan root siblings
        // for every declaration.
        let root = self.tree.root_node();
        let mut cursor = root.walk();
        let mut pending = root
            .named_children(&mut cursor)
            .filter(|node| node.kind() == "command")
            .collect::<Vec<_>>();
        let mut global_commands = HashSet::with_capacity(pending.len());
        while let Some(command) = pending.pop() {
            global_commands.insert(command.id());
            pending.extend(command.children_by_field_name("body", &mut cursor));
        }

        let language = tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE);
        patterns
            .into_iter()
            .flat_map(|pattern| {
                let query = Query::new(&language, &format!("{pattern} @command")).unwrap();
                let name_index = query.capture_index_for_name("name").unwrap();
                let command_index = query.capture_index_for_name("command").unwrap();
                let mut cursor = QueryCursor::new();
                cursor
                    .matches(&query, root, self.src.as_bytes())
                    .filter_map_deref(|m| {
                        let name = m.captures().iter().find(|c| c.index == name_index)?.node;
                        let command = m.captures().iter().find(|c| c.index == command_index)?.node;
                        (!name.is_missing() && global_commands.contains(&command.id()))
                            .then_some((name, command))
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn query_names(&self, patterns: impl IntoIterator<Item = &'static str>) -> Vec<String> {
        self.declarations(patterns)
            .into_iter()
            .map(|(name, _)| name.utf8_text(self.src.as_bytes()).unwrap().to_string())
            .collect()
    }

    pub fn global_types(&self) -> Vec<String> {
        self.query_names(TYPE_DEFINITIONS.iter().copied())
    }

    // names for other than types
    pub fn global_idents(&self) -> Vec<String> {
        self.query_names(
            CALLABLE_DEFINITIONS
                .iter()
                .chain(NON_CALLABLE_IDENT_DEFINITIONS)
                .copied(),
        )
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

    pub fn definition(&self, ident: &str, callable_only: bool) -> Option<Node<'_>> {
        let groups: &[_] = if callable_only {
            &[CALLABLE_DEFINITIONS]
        } else {
            &[
                TYPE_DEFINITIONS,
                CALLABLE_DEFINITIONS,
                NON_CALLABLE_IDENT_DEFINITIONS,
            ]
        };
        self.declarations(groups.iter().copied().flatten().copied())
            .into_iter()
            .find_map(|(name, command)| {
                (name.utf8_text(self.src.as_bytes()).unwrap() == ident).then_some(command)
            })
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
            // egglog-experimental
            "Rational",
            "Maybe",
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
            // egglog-experimental
            "rational",
            "get-size!",
            "get-node-size!",
            "maybe-none",
            "maybe-some",
            "maybe-unwrap",
            "maybe-unwrap-or",
            "unstable-catch",
            "unstable-maybe-match",
            "map-fold-kv",
            "f64-is-finite",
            "unstable-subst",
            "unstable-fresh!",
            "back-off",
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
                let mut cursor = owner.walk();
                let head = owner.children(&mut cursor).filter(|n| !n.is_extra()).nth(1);
                head.and_then(|n| n.utf8_text(self.src.as_bytes()).ok())
                    .unwrap_or("")
            };

            let attrs: &[&str] = match owner_name {
                "function" => &["merge", "no-merge", "unextractable"],
                "constructor" | "variant" => &["cost", "unextractable", "regions"],
                "rule" => &["ruleset", "name", "naive", "unsafe-seminaive", "no-decomp"],
                "rewrite" => &["when", "ruleset", "name", "subsume"],
                "birewrite" => &["when", "ruleset", "name"],
                "run" | "run-with" => &["until"],
                "extract" => &["extractor", "include-subsumed"],
                "print-function" => &["file", "mode", "extractor", "include-subsumed"],
                "print-stats" => &["file"],
                "multi-extract" => &["dag", "extractor"],
                "keep-best" => &["extractor"],
                "unstable-fresh!" => &["cost", "unextractable"],
                "back-off" => &["match-limit", "ban-length", "node-limit"],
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
            || is_inner(node, "primitive_inputs")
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
        } else if node.prev_sibling().is_some()
            && !(node.kind() == "ident"
                && node
                    .parent()
                    .is_some_and(|parent| parent.kind() == "scheduler_expr"))
        {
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
                // egglog-experimental
                "for",
                "with-ruleset",
                "with-dynamic-cost",
                "let-scheduler",
                "multi-extract",
                "keep-best",
                "print-table-stats",
                "primitive",
                "effsafe-regions",
                "set-cost",
                "set-effectful",
                "unstable-fresh!",
            ];
            const SCHEDULE_KEYWORDS: &[&str] = &[
                "saturate",
                "seq",
                "repeat",
                "run",
                "run-schedule",
                "print-size",
                "print-function",
                "extract",
                "push",
                "pop",
                "union",
                "set",
                "delete",
                "subsume",
                "panic",
                // egglog-experimental
                "let-scheduler",
                "run-with",
                "eval",
                "multi-extract",
                "keep-best",
                "print-table-stats",
                "primitive",
                "effsafe-regions",
            ];
            let keywords = if is_inner(node, "schedule") {
                SCHEDULE_KEYWORDS
            } else {
                KEYWORDS
            };

            let globals = self.globals_all();

            keywords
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

/// Every egglog program in the tree-sitter corpus (copied from upstream egglog) must
/// parse without errors.
#[test]
fn test_egglog_files_parse() {
    let failures = crate::corpus::programs()
        .into_iter()
        .filter_map(|(name, src)| {
            let src_tree = SrcTree::new(src);
            let diagnostics = src_tree.diagnostics();
            (!diagnostics.is_empty()).then(|| {
                format!(
                    "{}: {}\n{}",
                    name,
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
            .definition(ident, false)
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
fn experimental_declarations() {
    let src = r#"(with-ruleset custom
  (with-dynamic-cost
    (datatype* (Expr (Num i64)))
    (constructor Add (Expr Expr) Expr :cost 10)))
(primitive bump i64 i64 (+ _0 1))
(let-scheduler persistent (back-off))
(run-schedule (let-scheduler local (back-off)))
(fail (with-dynamic-cost (datatype Hidden (Bad))))"#;
    let src_tree = SrcTree::new(src.to_string());
    assert!(src_tree.diagnostics().is_empty());

    assert_eq!(src_tree.global_types(), ["Expr"]);
    assert_eq!(
        src_tree.global_idents(),
        ["Num", "Add", "bump", "persistent"]
    );
    for (name, command) in [
        ("Expr", "(datatype* (Expr (Num i64)))"),
        ("Num", "(datatype* (Expr (Num i64)))"),
        ("Add", "(constructor Add (Expr Expr) Expr :cost 10)"),
        ("bump", "(primitive bump i64 i64 (+ _0 1))"),
        ("persistent", "(let-scheduler persistent (back-off))"),
    ] {
        let declaration = src_tree.definition(name, false).unwrap();
        assert_eq!(declaration.utf8_text(src.as_bytes()).unwrap(), command);
    }
    assert!(src_tree.definition("local", false).is_none());
    assert!(src_tree.definition("Hidden", false).is_none());
}

#[test]
fn experimental_highlights() {
    let src = "(primitive bump i64 i64 (+ _0 1)) (let-scheduler s (back-off :match-limit 2))";
    let src_tree = SrcTree::new(src.to_string());
    let mut column = 0;
    let highlights = crate::semantic_tokens(&src_tree)
        .unwrap()
        .into_iter()
        .map(|token| {
            column += token.delta_start as usize;
            (
                &src[column..column + token.length as usize],
                &crate::LSP_LEGEND_TYPE[token.token_type as usize],
            )
        })
        .collect::<Vec<_>>();
    assert!(highlights.contains(&("primitive", &SemanticTokenType::KEYWORD)));
    assert!(highlights.contains(&("bump", &SemanticTokenType::FUNCTION)));
    assert!(highlights.contains(&("s", &SemanticTokenType::VARIABLE)));
    assert!(highlights.contains(&("back-off", &SemanticTokenType::FUNCTION)));
    assert!(highlights.contains(&(":match-limit", &SemanticTokenType::DECORATOR)));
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

    for (src, label) in [
        ("(|)", "with-dynamic-cost"),
        ("(with-dynamic-cost (|))", "constructor"),
        ("(run-schedule (|))", "run-with"),
        ("(run-schedule (|))", "eval"),
        ("(constructor C () T :|)", "regions"),
        ("(datatype T (C :|))", "regions"),
        ("(extract a :|)", "extractor"),
        ("(print-function C :|)", "include-subsumed"),
        ("(multi-extract 2 :|)", "dag"),
        ("(multi-extract 2 :extractor|)", "extractor"),
        ("(keep-best \"C\" :|)", "extractor"),
        ("(let a (unstable-fresh! T :|))", "unextractable"),
        ("(run-schedule (run-with s :|))", "until"),
        ("(let-scheduler s (  back-off :|))", "node-limit"),
        ("(let-scheduler s (back|))", "back-off"),
        ("(primitive f (|) i64 0)", "Maybe"),
        ("(primitive f (|) i64 0)", "Rational"),
        ("(let a (|))", "maybe-none"),
        ("(let a (|))", "unstable-fresh!"),
    ] {
        let column = src.find('|').unwrap();
        complete(&src.replace('|', ""), Point { row: 0, column }, label);
    }
}
