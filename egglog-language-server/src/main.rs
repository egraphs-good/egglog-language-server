use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::RwLock;

use dashmap::mapref::one::Ref;
use dashmap::DashMap;
use tower_lsp::jsonrpc::{Error, Result};
use tower_lsp::lsp_types::*;
use tower_lsp::{Client, LanguageServer, LspService, Server};
use tree_sitter::Node;
use tree_sitter_highlight::{Highlight, HighlightConfiguration, HighlightEvent, Highlighter};

#[cfg(test)]
mod corpus;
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
    desugar_config: RwLock<DesugarConfig>,
    document_map: DashMap<Url, SrcTree>,
}

#[derive(Debug, Default)]
struct DesugarConfig {
    managed: bool,
    executable: Option<String>,
}

fn managed_desugar_executable(settings: &LSPAny) -> Option<String> {
    // The client resolves the executable and authorizes its use.
    if settings.get("enableDesugar")?.as_bool()? {
        let path = settings.get("executablePath")?.as_str()?;
        if Path::new(path).is_absolute() && !path.contains('\0') {
            return Some(path.to_owned());
        }
    }
    None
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

fn desugar(executable: &str, src: &str) -> anyhow::Result<String> {
    use std::io::Write;

    let mut child = std::process::Command::new(executable)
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

fn navigation_target(node: Node, source: &str) -> Option<(String, bool)> {
    let callable_only = match node.kind() {
        "ident" | "type" => false,
        // These are the experimental heads with a generic call alternative in
        // grammar.js. The parser prefers the special form for ambiguous input.
        "for" | "with-ruleset" | "with-dynamic-cost" | "let-scheduler" | "multi-extract"
        | "keep-best" | "print-table-stats" | "primitive" | "effsafe-regions" | "set-cost"
        | "set-effectful" | "unstable-fresh!" => {
            let mut previous = node.prev_sibling()?;
            while previous.is_extra() {
                previous = previous.prev_sibling()?;
            }
            if previous.kind() != "lparen" {
                return None;
            }
            true
        }
        _ => return None,
    };
    Some((
        node.utf8_text(source.as_bytes()).ok()?.to_owned(),
        callable_only,
    ))
}

impl Backend {
    fn new(client: Client) -> Self {
        Self {
            client,
            workspace: RwLock::new(None),
            desugar_config: RwLock::new(DesugarConfig::default()),
            document_map: DashMap::new(),
        }
    }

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

    fn definition(&self, url: Url, ident: &str, callable_only: bool) -> Option<Definition> {
        let mut visited = HashSet::new();

        let mut stack = vec![url];

        while let Some(url) = stack.pop() {
            if visited.contains(&url) {
                continue;
            }
            if let Some(src_tree) = self.load(&url) {
                if let Some(node) = src_tree.definition(ident, callable_only) {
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
        let options = params.initialization_options.as_ref();
        *self.desugar_config.write().unwrap() =
            if let Some(settings) = options.and_then(|options| options.get("egglog")) {
                DesugarConfig {
                    managed: true,
                    executable: managed_desugar_executable(settings),
                }
            } else {
                let enable_desugar = options
                    .and_then(|options| options.get("enableDesugar")?.as_bool())
                    .unwrap_or(true);
                DesugarConfig {
                    managed: false,
                    executable: enable_desugar.then(|| {
                        options
                            .and_then(|options| options.get("executablePath")?.as_str())
                            .filter(|path| !path.is_empty())
                            .unwrap_or("egglog")
                            .to_owned()
                    }),
                }
            };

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

    async fn did_change_configuration(&self, params: DidChangeConfigurationParams) {
        let mut config = self.desugar_config.write().unwrap();
        if config.managed {
            config.executable = params
                .settings
                .get("egglog")
                .and_then(managed_desugar_executable);
        }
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
        fn desugar_node(executable: &str, mut node: Node, src: &str) -> Option<String> {
            // Keep enclosing wrappers and schedules intact when hovering a
            // command inside them. The marker must sit between root commands.
            loop {
                let parent = node.parent()?;
                if parent.kind() == "source_file" {
                    break;
                }
                node = parent;
            }
            if node.kind() != "command" {
                return None;
            }

            // need to make sure marker is not present in source
            let marker = unique_marker(src);

            let src = format!(
                "{}\n(let {marker} 0)\n{}",
                &src[..node.start_byte()],
                &src[node.start_byte()..node.end_byte()]
            );

            // The marker global may desugar into several lines, so keep only what follows the last one.
            desugar(executable, &src).ok().map(|s| {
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

        let executable = self.desugar_config.read().unwrap().executable.clone();
        let desugar_result = executable
            .as_deref()
            .and_then(|executable| desugar_node(executable, node, src_tree.src()));

        let target = navigation_target(node, src_tree.src());
        drop(src_tree);

        if let Some(definition) = target.and_then(|(ident, callable_only)| {
            self.definition(pos.text_document.uri, &ident, callable_only)
        }) {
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

        let Some((ident, callable_only)) = navigation_target(node, src_tree.src()) else {
            return Ok(None);
        };

        drop(src_tree);

        if let Some(def) = self.definition(
            params.text_document_position_params.text_document.uri,
            &ident,
            callable_only,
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

    let (service, socket) = LspService::new(Backend::new);
    Server::new(stdin, stdout, socket).serve(service).await;
}

#[tokio::test]
async fn standalone_desugar_options_ignore_workspace_settings() {
    let mut settings: LSPAny = r#"{"egglog":{"executablePath":null,"enableDesugar":true}}"#
        .parse()
        .unwrap();
    settings["egglog"]["executablePath"] = std::env::temp_dir()
        .join("custom egglog")
        .to_str()
        .unwrap()
        .into();
    for (options, expected) in [
        (None, Some("egglog")),
        (
            Some(r#"{"executablePath": "egglog-experimental"}"#),
            Some("egglog-experimental"),
        ),
        (
            Some(r#"{"executablePath": "/tmp/custom egglog", "enableDesugar": true}"#),
            Some("/tmp/custom egglog"),
        ),
        (
            Some(r#"{"executablePath": "egglog-experimental", "enableDesugar": false}"#),
            None,
        ),
        (
            Some(r#"{"executablePath": "", "enableDesugar": "invalid"}"#),
            Some("egglog"),
        ),
    ] {
        let (service, _) = LspService::new(Backend::new);
        let backend = service.inner();
        backend
            .initialize(InitializeParams {
                initialization_options: options.map(|json| json.parse().unwrap()),
                ..InitializeParams::default()
            })
            .await
            .unwrap();
        assert_eq!(
            backend.desugar_config.read().unwrap().executable.as_deref(),
            expected
        );
        for settings in [LSPAny::Null, settings.clone()] {
            backend
                .did_change_configuration(DidChangeConfigurationParams { settings })
                .await;
            assert_eq!(
                backend.desugar_config.read().unwrap().executable.as_deref(),
                expected
            );
        }
    }
}

#[cfg(unix)]
#[tokio::test]
async fn managed_desugar_follows_configuration_on_open_document() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir =
        std::env::temp_dir().join(format!("egglog-config-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&temp_dir).unwrap();
    let [first, second] = ["first binary", "second binary"].map(|name| {
        let path = temp_dir.join(name);
        std::fs::write(
            &path,
            format!("#!/bin/sh\ncat >/dev/null\nprintf '%s\\n' '{name}'\n"),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        path
    });
    let settings = |path: &Path, enabled: bool| {
        let mut settings: LSPAny = r#"{"egglog":{}}"#.parse().unwrap();
        settings["egglog"]["executablePath"] = path.to_str().unwrap().into();
        settings["egglog"]["enableDesugar"] = enabled.into();
        settings
    };

    let (service, _) = LspService::new(Backend::new);
    let backend = service.inner();
    backend
        .initialize(InitializeParams {
            initialization_options: Some(settings(&first, false)),
            ..InitializeParams::default()
        })
        .await
        .unwrap();
    let uri = Url::from_file_path(temp_dir.join("document.egg")).unwrap();
    backend
        .did_open(DidOpenTextDocumentParams {
            text_document: tower_lsp::lsp_types::TextDocumentItem::new(
                uri.clone(),
                "egglog".into(),
                1,
                "(let $x 1)\n(check (= $x 1))".into(),
            ),
        })
        .await;
    let check_hover = async |expected: Option<&str>| {
        let hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri.clone()),
                    Position::new(1, 11),
                ),
                work_done_progress_params: Default::default(),
            })
            .await
            .unwrap()
            .unwrap();
        let HoverContents::Scalar(MarkedString::String(markdown)) = hover.contents else {
            panic!("expected Markdown hover content");
        };
        assert!(markdown.contains("#### Definition\n\n```egglog\n(let $x 1)"));
        let desugared = markdown
            .split_once("#### Desugar\n\n```egglog\n")
            .map(|(_, code)| code.strip_suffix("\n```").unwrap());
        assert_eq!(desugared, expected);
        assert_eq!(
            backend.desugar_config.read().unwrap().executable.is_some(),
            expected.is_some()
        );
    };

    check_hover(None).await;
    for (settings, expected) in [
        (settings(&first, true), Some("first binary")),
        (settings(&second, true), Some("second binary")),
        (settings(&second, false), None),
        (settings(&first, true), Some("first binary")),
        (r#"{"egglog":null}"#.parse().unwrap(), None),
        (settings(&first, true), Some("first binary")),
        (r#"{}"#.parse().unwrap(), None),
        (settings(&first, true), Some("first binary")),
        (settings(Path::new("./egglog"), true), None),
        (settings(&second, true), Some("second binary")),
    ] {
        backend
            .did_change_configuration(DidChangeConfigurationParams { settings })
            .await;
        check_hover(expected).await;
    }
    std::fs::remove_dir_all(temp_dir).unwrap();
}

#[tokio::test]
async fn malformed_managed_startup_does_not_use_standalone_options() {
    let (service, _) = LspService::new(Backend::new);
    let backend = service.inner();
    backend
        .initialize(InitializeParams {
            initialization_options: Some(
                r#"{"egglog":null,"executablePath":"egglog-experimental"}"#
                    .parse()
                    .unwrap(),
            ),
            ..InitializeParams::default()
        })
        .await
        .unwrap();
    let config = backend.desugar_config.read().unwrap();
    assert!(config.managed);
    assert!(config.executable.is_none());
}

#[cfg(unix)]
#[tokio::test]
async fn hover_desugars_complete_root_commands_only_when_enabled() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let temp_dir =
        std::env::temp_dir().join(format!("egglog-hover-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&temp_dir).unwrap();
    let executable = temp_dir.join("custom egglog");
    let payload_file = executable.with_extension("payload");
    std::fs::write(&executable, "#!/bin/sh\ntee \"$0.payload\"\n").unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();

    let mut cases = Vec::new();
    let wrapper = "(with-dynamic-cost\n  (datatype Expr (Num i64)))";
    let schedule = "(run-schedule (multi-extract (Num 1)))";
    for (enable_desugar, prefix, command, position, declaration) in [
        (
            false,
            "(let $x 1)\n",
            "(check (= $x 1))",
            Position::new(1, 11),
            "(let $x 1)",
        ),
        (
            true,
            "(sort Existing)\n",
            wrapper,
            Position::new(2, 20),
            "(datatype Expr (Num i64))",
        ),
        (
            true,
            "(datatype Expr (Num i64))\n",
            schedule,
            Position::new(1, 30),
            "(datatype Expr (Num i64))",
        ),
    ] {
        let (service, _) = LspService::new(Backend::new);
        let backend = service.inner();
        let mut params = InitializeParams {
            initialization_options: Some("{}".parse().unwrap()),
            ..InitializeParams::default()
        };
        let options = params.initialization_options.as_mut().unwrap();
        options["executablePath"] = executable.to_str().unwrap().into();
        options["enableDesugar"] = enable_desugar.into();
        backend.initialize(params).await.unwrap();

        let uri = Url::from_file_path(temp_dir.join("document.egg")).unwrap();
        backend.document_map.insert(
            uri.clone(),
            SrcTree::new(format!("{prefix}{command}\n(check)\n")),
        );
        let hover = backend
            .hover(HoverParams {
                text_document_position_params: TextDocumentPositionParams::new(
                    TextDocumentIdentifier::new(uri),
                    position,
                ),
                work_done_progress_params: Default::default(),
            })
            .await;
        let payload = std::fs::read_to_string(&payload_file).ok();
        if payload.is_some() {
            std::fs::remove_file(&payload_file).unwrap();
        }
        cases.push((enable_desugar, payload, hover, prefix, command, declaration));
    }
    std::fs::remove_dir_all(temp_dir).unwrap();

    for (enable_desugar, payload, hover, prefix, command, declaration) in cases {
        assert_eq!(
            payload,
            enable_desugar.then(|| format!("{prefix}\n(let $__egglog_ls_marker0 0)\n{command}"))
        );
        let HoverContents::Scalar(MarkedString::String(markdown)) =
            hover.unwrap().unwrap().contents
        else {
            panic!("expected Markdown hover content");
        };
        assert!(markdown.contains(&format!("#### Definition\n\n```egglog\n{declaration}")));
        assert_eq!(markdown.contains("#### Desugar"), enable_desugar);
        assert_eq!(markdown.contains(command), enable_desugar);
    }
}

#[tokio::test]
async fn navigation_resolves_ambiguous_heads_as_known_callees() {
    let (service, _) = LspService::new(Backend::new);
    let backend = service.inner();
    let uri = Url::parse("file:///navigation.egg").unwrap();
    let declaration = "(relation print-table-stats ())";
    let src = format!(
        "{declaration}\n(sort keep-best)\n(relation check ())\n(print-table-stats)\n(check (print-table-stats))\n(keep-best)\n(with-dynamic-cost)\n"
    );
    backend.document_map.insert(uri.clone(), SrcTree::new(src));

    for (position, resolves) in [
        (Position::new(3, 5), true),  // Ambiguous command head.
        (Position::new(4, 9), true),  // Ordinary call within a fact.
        (Position::new(4, 3), false), // Core keyword.
        (Position::new(5, 3), false), // Experimental head with a same-named type.
        (Position::new(6, 3), false), // Experimental head with no declaration.
    ] {
        let text_document_position_params =
            TextDocumentPositionParams::new(TextDocumentIdentifier::new(uri.clone()), position);
        let definition = backend
            .goto_definition(GotoDefinitionParams {
                text_document_position_params: text_document_position_params.clone(),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap();
        let hover = backend
            .hover(HoverParams {
                text_document_position_params,
                work_done_progress_params: Default::default(),
            })
            .await
            .unwrap();
        if resolves {
            assert_eq!(
                definition,
                Some(GotoDefinitionResponse::Scalar(Location::new(
                    uri.clone(),
                    Range::new(
                        Position::new(0, 0),
                        Position::new(0, declaration.len() as u32)
                    ),
                )))
            );
            let HoverContents::Scalar(MarkedString::String(markdown)) = hover.unwrap().contents
            else {
                panic!("expected Markdown hover content");
            };
            assert!(markdown.contains(declaration));
        } else {
            assert!(definition.is_none());
            assert!(hover.is_none());
        }
    }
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
    fn corpus_stays_in_bounds() {
        for (_, src) in crate::corpus::programs() {
            tokens(&src);
        }
    }
}
