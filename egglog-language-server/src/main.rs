use std::collections::HashSet;
use std::process::Stdio;
use std::sync::RwLock;

use dashmap::mapref::one::Ref;
use dashmap::DashMap;
use tower_lsp::jsonrpc::{Error, Result};
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};
use tree_sitter::Node;
use tree_sitter_highlight::{Highlight, HighlightConfiguration, HighlightEvent, Highlighter};

mod position;
mod src_tree;

use src_tree::SrcTree;

// Token types for language server side
pub const LSP_LEGEND_TYPE: &[SemanticTokenType] = &[
    SemanticTokenType::KEYWORD,
    SemanticTokenType::FUNCTION,
    SemanticTokenType::TYPE,
    SemanticTokenType::DECORATOR,
    SemanticTokenType::VARIABLE,
    SemanticTokenType::NUMBER,
    SemanticTokenType::STRING,
    SemanticTokenType::COMMENT,
    SemanticTokenType::OPERATOR,
    SemanticTokenType::PARAMETER,
];
// Token types for Tree-sitter side
// Both must match indices
const TS_HIGHLIGHT_NAMES: &[&str] = &[
    "keyword",
    "function",
    "type",
    "attribute",
    "variable",
    "number",
    "string",
    "comment",
];

#[derive(Debug)]
struct Backend {
    client: Client,
    workspace: RwLock<Option<Url>>,
    document_map: DashMap<Url, SrcTree>,
}

struct TextDocumentItem {
    uri: Url,
    text: String,
    version: i32,
}

struct Definition {
    src: String,
    url: Url,
    range: Range,
}

fn desugar(src: &str) -> anyhow::Result<String> {
    use std::io::Write;

    let mut child = std::process::Command::new("egglog")
        .args(["--mode", "desugar", "/dev/stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    write!(child.stdin.take().unwrap(), "{}", src)?;

    let output = child.wait_with_output()?;

    if !output.status.success() {
        anyhow::bail!("child process fail");
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Semantic tokens for a document, delta-encoded as LSP expects.
///
/// Tokens are built from the highlighted byte spans tree-sitter-highlight
/// reports, converted to UTF-16 columns, and split at line breaks because a
/// token must not span lines.
fn semantic_tokens(src_tree: &SrcTree) -> anyhow::Result<Vec<SemanticToken>> {
    let mut config = HighlightConfiguration::new(
        tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE),
        "egglog",
        tree_sitter_egglog::HIGHLIGHTS_QUERY,
        "",
        "",
    )?;
    config.configure(TS_HIGHLIGHT_NAMES);

    let src = src_tree.src();
    let index = src_tree.line_index();

    let mut highlighter = Highlighter::new();
    let events = highlighter.highlight(&config, src.as_bytes(), None, None, |_| None)?;

    let mut stack: Vec<Highlight> = Vec::new();
    let mut tokens = Vec::new();
    let (mut prev_line, mut prev_start) = (0u32, 0u32);

    for event in events {
        match event? {
            HighlightEvent::HighlightStart(h) => stack.push(h),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let Some(&Highlight(token_type)) = stack.last() else {
                    continue;
                };
                for line in index.line_of(start)..=index.line_of(end.max(start + 1) - 1) {
                    let range = index.line_range(src, line);
                    let (s, e) = (start.max(range.start), end.min(range.end));
                    if s >= e {
                        continue;
                    }
                    let line = line as u32;
                    let col = position::utf16_len(&src[range.start..s]);
                    debug_assert!((line, col) >= (prev_line, prev_start));
                    tokens.push(SemanticToken {
                        delta_line: line - prev_line,
                        delta_start: if line == prev_line {
                            col - prev_start
                        } else {
                            col
                        },
                        length: position::utf16_len(&src[s..e]),
                        token_type: token_type as u32,
                        token_modifiers_bitset: 0,
                    });
                    (prev_line, prev_start) = (line, col);
                }
            }
        }
    }

    Ok(tokens)
}

fn unique_marker(src: &str) -> String {
    (0..)
        .map(|i| format!("$__egglog_ls_marker{i}"))
        .find(|m| !src.contains(m.as_str()))
        .unwrap()
}

impl Backend {
    async fn on_change(&self, params: TextDocumentItem) {
        // TODO: Support incremental update
        let src_tree = SrcTree::new(params.text);
        let diagnostics = src_tree.diagnostics();

        self.document_map.insert(params.uri.clone(), src_tree);
        self.client
            .publish_diagnostics(params.uri, diagnostics, Some(params.version))
            .await;
    }

    fn url(&self, path: &str) -> Option<Url> {
        self.workspace
            .read()
            .unwrap()
            .as_ref()
            .and_then(|root| root.join(path).ok())
    }

    fn load(&self, url: &Url) -> Option<Ref<'_, Url, SrcTree>> {
        self.document_map
            .entry(url.clone())
            .or_try_insert_with(|| {
                let src = std::fs::read_to_string(url.path())?;
                let src_tree = SrcTree::new(src);
                std::io::Result::Ok(src_tree)
            })
            .map(|rm| rm.downgrade())
            .ok()
    }

    fn definition(&self, url: Url, ident: &str) -> Option<Definition> {
        let mut visited = HashSet::new();

        let mut stack = vec![url];

        while let Some(url) = stack.pop() {
            if visited.contains(&url) {
                continue;
            }
            if let Some(src_tree) = self.load(&url) {
                if let Some(node) = src_tree.definition(ident) {
                    let src = src_tree.src();
                    let src = node.utf8_text(src.as_bytes()).unwrap().to_string();
                    let range = src_tree.lsp_range(node);

                    return Some(Definition { src, url, range });
                }

                for path in src_tree.includes() {
                    if let Some(url) = self.url(&path) {
                        stack.push(url);
                    }
                }
            }
            visited.insert(url);
        }

        None
    }
}

#[tower_lsp::async_trait]
impl LanguageServer for Backend {
    async fn initialize(&self, params: InitializeParams) -> Result<InitializeResult> {
        *self.workspace.write().unwrap() = params
            .workspace_folders
            .and_then(|v| v.first().map(|w| w.uri.clone()))
            .map(|url| {
                let mut s = url.to_string();
                if !s.ends_with('/') {
                    s.push('/');
                }
                Url::parse(s.as_str()).unwrap()
            });

        Ok(InitializeResult {
            capabilities: ServerCapabilities {
                text_document_sync: Some(TextDocumentSyncCapability::Kind(
                    TextDocumentSyncKind::FULL,
                )),
                // diagnostic_provider: Some(DiagnosticServerCapabilities::Simple(true)),
                semantic_tokens_provider: Some(
                    SemanticTokensServerCapabilities::SemanticTokensRegistrationOptions(
                        SemanticTokensRegistrationOptions {
                            text_document_registration_options: {
                                TextDocumentRegistrationOptions {
                                    document_selector: Some(vec![DocumentFilter {
                                        language: Some("egglog".to_string()),
                                        scheme: Some("file".to_string()),
                                        pattern: None,
                                    }]),
                                }
                            },
                            semantic_tokens_options: SemanticTokensOptions {
                                work_done_progress_options: WorkDoneProgressOptions::default(),
                                legend: SemanticTokensLegend {
                                    token_types: LSP_LEGEND_TYPE.into(),
                                    token_modifiers: vec![],
                                },
                                range: Some(false),
                                full: Some(SemanticTokensFullOptions::Bool(true)),
                            },
                            static_registration_options: StaticRegistrationOptions::default(),
                        },
                    ),
                ),
                document_formatting_provider: Some(OneOf::Left(true)),
                hover_provider: Some(HoverProviderCapability::Simple(true)),
                completion_provider: Some(CompletionOptions {
                    resolve_provider: Some(false),
                    trigger_characters: Some(vec![
                        "(".to_string(),
                        " ".to_string(),
                        ":".to_string(),
                    ]),
                    work_done_progress_options: Default::default(),
                    all_commit_characters: None,
                    completion_item: None,
                }),
                definition_provider: Some(OneOf::Left(true)),
                ..Default::default()
            },
            ..Default::default()
        })
    }

    async fn initialized(&self, _: InitializedParams) {
        self.client
            .log_message(MessageType::INFO, "server initialized!")
            .await;
    }

    async fn shutdown(&self) -> Result<()> {
        Ok(())
    }

    async fn did_open(&self, params: DidOpenTextDocumentParams) {
        self.client
            .log_message(MessageType::INFO, "file opened!")
            .await;
        let _ = self
            .on_change(TextDocumentItem {
                uri: params.text_document.uri,
                text: params.text_document.text,
                version: params.text_document.version,
            })
            .await;
    }

    async fn did_change(&self, mut params: DidChangeTextDocumentParams) {
        self.client
            .log_message(MessageType::INFO, "did_change")
            .await;
        let _ = self
            .on_change(TextDocumentItem {
                uri: params.text_document.uri,
                text: std::mem::take(&mut params.content_changes[0].text),
                version: params.text_document.version,
            })
            .await;
    }

    async fn did_save(&self, _: DidSaveTextDocumentParams) {
        self.client
            .log_message(MessageType::INFO, "file saved!")
            .await;
    }
    async fn did_close(&self, param: DidCloseTextDocumentParams) {
        self.client
            .log_message(MessageType::INFO, "file closed!")
            .await;

        self.document_map.remove(&param.text_document.uri);
    }

    async fn semantic_tokens_full(
        &self,
        params: SemanticTokensParams,
    ) -> Result<Option<SemanticTokensResult>> {
        self.client
            .log_message(MessageType::INFO, "semantic_tokens_full")
            .await;

        let src_tree = self
            .document_map
            .get(&params.text_document.uri)
            .ok_or_else(Error::internal_error)?;

        let semantic_tokens = semantic_tokens(&src_tree).map_err(|_| Error::internal_error())?;

        if semantic_tokens.is_empty() {
            Ok(None)
        } else {
            Ok(Some(SemanticTokensResult::Tokens(SemanticTokens {
                result_id: None,
                data: semantic_tokens,
            })))
        }
    }

    async fn formatting(&self, params: DocumentFormattingParams) -> Result<Option<Vec<TextEdit>>> {
        let src_tree = self
            .document_map
            .get(&params.text_document.uri)
            .ok_or_else(Error::internal_error)?;
        let fmt = src_tree.formatted(params.options.tab_size as usize);

        let lines = src_tree.tree().root_node().end_position().row;

        Ok(Some(vec![TextEdit {
            range: Range {
                start: Position {
                    line: 0,
                    character: 0,
                },
                end: Position {
                    line: lines as u32 + 1,
                    character: 0,
                },
            },
            new_text: fmt,
        }]))
    }

    async fn hover(&self, params: HoverParams) -> Result<Option<Hover>> {
        fn desugar_node(mut node: Node, src: &str) -> Option<String> {
            while node.kind() != "command" {
                let Some(p) = node.parent() else {
                    return None;
                };

                node = p;
            }

            // need to make sure marker is not present in source
            let marker = unique_marker(src);

            let src = format!(
                "{}\n(let {marker} 0)\n{}",
                &src[..node.start_byte()],
                &src[node.start_byte()..node.end_byte()]
            );

            // The marker global may desugar into several lines, so keep only what follows the last one.
            desugar(&src).ok().map(|s| {
                let lines = s.lines().collect::<Vec<_>>();
                let start = lines
                    .iter()
                    .rposition(|line| line.contains(&marker))
                    .map_or(0, |i| i + 1);
                lines[start..].join("\n")
            })
        }

        let pos = params.text_document_position_params;

        let src_tree = self
            .document_map
            .get(&pos.text_document.uri)
            .ok_or_else(|| Error::invalid_params("unknown uri"))?;

        let root = src_tree.tree().root_node();

        let position = src_tree.ts_point(pos.position);

        let node = root
            .descendant_for_point_range(position, position)
            .ok_or_else(|| Error::invalid_params("Position out of range"))?;

        let mut markdown = String::new();

        let desugar_result = desugar_node(node, src_tree.src());

        let ident = if node.kind() == "ident" || node.kind() == "type" {
            Some(
                node.utf8_text(src_tree.src().as_bytes())
                    .unwrap()
                    .to_string(),
            )
        } else {
            None
        };
        drop(src_tree);

        if let Some(definition) =
            ident.and_then(|ident| self.definition(pos.text_document.uri.clone(), &ident))
        {
            markdown.push_str(&format!(
                "#### Definition\n\n```egglog\n{}\n```\n",
                definition.src
            ));
        }

        if let Some(desugared) = desugar_result {
            markdown.push_str(&format!("#### Desugar\n\n```egglog\n{}\n```", desugared));
        }

        if markdown.is_empty() {
            Ok(None)
        } else {
            Ok(Some(Hover {
                contents: HoverContents::Scalar(MarkedString::String(markdown)),
                range: None,
            }))
        }
    }

    async fn completion(&self, params: CompletionParams) -> Result<Option<CompletionResponse>> {
        self.client
            .log_message(MessageType::INFO, "completion")
            .await;

        let uri = &params.text_document_position.text_document.uri;

        let src_tree = self
            .document_map
            .get(uri)
            .ok_or_else(Error::internal_error)?;

        let pos = src_tree.ts_point(params.text_document_position.position);

        let items = src_tree.completion(pos);

        if items.is_empty() {
            Ok(None)
        } else {
            Ok(Some(CompletionResponse::Array(items)))
        }
    }

    async fn goto_definition(
        &self,
        params: GotoDefinitionParams,
    ) -> Result<Option<GotoDefinitionResponse>> {
        self.client
            .log_message(MessageType::INFO, "goto_definition")
            .await;

        let src_tree = self
            .document_map
            .get(&params.text_document_position_params.text_document.uri)
            .ok_or_else(|| Error::invalid_params("unknown uri"))?;

        let root = src_tree.tree().root_node();
        let p = src_tree.ts_point(params.text_document_position_params.position);
        let Some(node) = root.descendant_for_point_range(p, p) else {
            return Ok(None);
        };

        if node.kind() != "ident" && node.kind() != "type" {
            return Ok(None);
        }

        let ident = node
            .utf8_text(src_tree.src().as_bytes())
            .unwrap()
            .to_string();

        drop(src_tree);

        if let Some(def) = self.definition(
            params.text_document_position_params.text_document.uri,
            &ident,
        ) {
            Ok(Some(GotoDefinitionResponse::Scalar(Location {
                uri: def.url,
                range: def.range,
            })))
        } else {
            Ok(None)
        }
    }
}

#[tokio::main]
async fn main() {
    let stdin = tokio::io::stdin();
    let stdout = tokio::io::stdout();

    let (service, socket) = LspService::new(|client| Backend {
        client,
        workspace: RwLock::new(None),
        document_map: DashMap::new(),
    });
    Server::new(stdin, stdout, socket).serve(service).await;
}

#[test]
fn test_highlights_query_loads() {
    let mut config = HighlightConfiguration::new(
        tree_sitter::Language::new(tree_sitter_egglog::LANGUAGE),
        "egglog",
        tree_sitter_egglog::HIGHLIGHTS_QUERY,
        "",
        "",
    )
    .unwrap();
    config.configure(TS_HIGHLIGHT_NAMES);
}

#[test]
fn test_unique_marker_not_in_source() {
    assert_eq!(unique_marker("(let $x 1)"), "$__egglog_ls_marker0");

    let src = "(let $__egglog_ls_marker0 1)\n(let $y $__egglog_ls_marker1)";
    let marker = unique_marker(src);
    assert!(!src.contains(&marker));
}

#[cfg(test)]
mod semantic_token_tests {
    use super::*;

    const KEYWORD: u32 = 0;
    const TYPE: u32 = 2;
    const VARIABLE: u32 = 4;
    const NUMBER: u32 = 5;
    const STRING: u32 = 6;

    /// Decodes tokens to absolute `(line, column, length, type)` and checks that
    /// every token lies within its line, in UTF-16 units.
    fn tokens(src: &str) -> Vec<(u32, u32, u32, u32)> {
        let src_tree = SrcTree::new(src.to_string());
        let lines: Vec<&str> = src.split('\n').collect();
        let (mut line, mut col) = (0, 0);
        semantic_tokens(&src_tree)
            .unwrap()
            .into_iter()
            .map(|t| {
                if t.delta_line == 0 {
                    col += t.delta_start;
                } else {
                    col = t.delta_start;
                }
                line += t.delta_line;
                let text = lines[line as usize].trim_end_matches('\r');
                assert!(t.length > 0, "empty token at {line}:{col} in {src:?}");
                assert!(
                    col + t.length <= position::utf16_len(text),
                    "token {line}:{col}+{} past end of line {text:?}",
                    t.length
                );
                (line, col, t.length, t.token_type)
            })
            .collect()
    }

    #[test]
    fn ascii() {
        assert_eq!(
            tokens("(relation R (i64))\n(R 1)\n"),
            [
                (0, 1, 8, KEYWORD),
                (0, 10, 1, VARIABLE),
                (0, 13, 3, TYPE),
                (1, 1, 1, VARIABLE),
                (1, 3, 1, NUMBER),
            ]
        );
    }

    #[test]
    fn emoji() {
        // "😃" is 4 bytes in UTF-8 but 2 code units in UTF-16.
        assert_eq!(
            tokens(r#"(check (= "😃" "😃"))"#),
            [
                (0, 1, 5, KEYWORD),
                (0, 8, 1, KEYWORD),
                (0, 10, 4, STRING),
                (0, 15, 4, STRING),
            ]
        );
    }

    #[test]
    fn multiline_string() {
        assert_eq!(
            tokens("(let $s \"a😃\nbc\")\n(let $t 1)"),
            [
                (0, 1, 3, KEYWORD),
                (0, 5, 2, VARIABLE),
                (0, 8, 4, STRING),
                (1, 0, 3, STRING),
                (2, 1, 3, KEYWORD),
                (2, 5, 2, VARIABLE),
                (2, 8, 1, NUMBER),
            ]
        );
    }

    #[test]
    fn crlf() {
        assert_eq!(
            tokens("(let $s \"a\r\nb\")\r\n"),
            [
                (0, 1, 3, KEYWORD),
                (0, 5, 2, VARIABLE),
                (0, 8, 2, STRING),
                (1, 0, 2, STRING),
            ]
        );
    }

    #[test]
    fn fixtures_stay_in_bounds() {
        fn walk(dir: &std::path::Path, files: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, files);
                } else if path.extension().is_some_and(|e| e == "egg") {
                    files.push(path);
                }
            }
        }
        let mut files = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests"),
            &mut files,
        );
        assert!(!files.is_empty());
        for file in files {
            tokens(&std::fs::read_to_string(&file).unwrap());
        }
    }
}
