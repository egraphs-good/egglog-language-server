# egglog language server

[![VS Code Marketplace](https://img.shields.io/badge/VS%20Code%20Marketplace-install-007ACC)](https://marketplace.visualstudio.com/items?itemName=egraphs-good.egglog)
[![Open VSX](https://img.shields.io/badge/Open%20VSX-install-C160EF)](https://open-vsx.org/extension/egraphs-good/egglog)
[![GitHub Releases](https://img.shields.io/github/v/release/egraphs-good/egglog-language-server?label=GitHub%20Releases)](https://github.com/egraphs-good/egglog-language-server/releases/latest)

A language server and VS Code extension for [Egglog](https://github.com/egraphs-good/egglog)
3.0+ and the [egglog-experimental](https://github.com/egraphs-good/egglog-experimental)
syntax.

## Install

- **VS Code** — install from the [VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=egraphs-good.egglog),
  run `ext install egraphs-good.egglog` in Quick Open, or run
  `code --install-extension egraphs-good.egglog`.
- **VSCodium, Cursor, Windsurf, and other Open VSX editors** — find [Egglog on Open VSX](https://open-vsx.org/extension/egraphs-good/egglog)
  and search for `egraphs-good.egglog` in your editor’s Extensions view.
  With the editor’s CLI installed, you can also run
  `codium --install-extension egraphs-good.egglog` or `cursor --install-extension egraphs-good.egglog`.
- **Install a VSIX manually** — download a package from
  [GitHub Releases](https://github.com/egraphs-good/egglog-language-server/releases/latest).
  Choose `egglog-<version>-<platform>.vsix` for your platform or `egglog-<version>.vsix`
  to build from source. Use **Extensions: Install from VSIX…** to install the file.

The registries select a package for the editor host. Packages for macOS Intel
and Apple Silicon, Linux x64 and arm64 (glibc 2.28 or newer), and Windows x64
include a prebuilt language server. The universal source package is the fallback
when the editor has no matching native package.
The source package builds the server on first opening an `.egg` file. For that
package, install stable Rust (1.90 or newer) and Cargo through
[rustup](https://rustup.rs/), and have a C compiler available on the editor host.
For Egglog versions before 3.0, use the [legacy VS Code extension](https://marketplace.visualstudio.com/items?itemName=hatookov.egglog-language)
while it remains available.

### Standalone language server

For editors with an LSP client such as Neovim, Helix, or Zed, install the binary
and configure the editor to launch `egglog-language-server` for `.egg` files.

```sh
cargo install --git https://github.com/egraphs-good/egglog-language-server --locked egglog-language-server
```

## Features

- [x] Press F7 to run egglog file
- [x] Press F8 to desugar egglog file
- [x] Press F9 to run egglog file with `--to-dot` and show dot file
- [x] Syntax highlighting
- [x] Parser Diagnostics
- [x] Formatting
- [x] Hover
    - [x] Definition
    - [x] Desugar
- [x] Completion
    - [x] Keywords
    - [x] Global variables
- [x] GOTO Definition

## Egglog CLI

For CLI commands, install Egglog 3.0 or newer (`cargo install egglog`) or `egglog-experimental`.

With `egglog.executablePath` empty (Auto), the extension looks for
`egglog-experimental` first, then `egglog` on the VS Code host's `PATH`.
Set it explicitly to a binary name on `PATH` or an absolute path to override
Auto. The status bar shows the active executable when an Egglog file is
focused. Click it to open the setting. Changes to the setting or Workspace
Trust apply without reloading the window.

Run, Desugar, Dot Preview, and hover desugaring require a trusted workspace.
Syntax highlighting, diagnostics, completion, formatting, and navigation
work in Restricted Mode and without an Egglog executable. On Windows, select
a native `.exe`; hover desugaring currently requires `/dev/stdin` and is
unavailable there.

Standalone LSP clients use `egglog` by default. Pass
`initializationOptions: { executablePath: "egglog-experimental" }` to select
the experimental executable, or set `enableDesugar: false` to disable hover
desugaring.

Additionally, this project uses tree-sitter ABI 15, so any use of the Python, Go, Node, or Rust bindings must ensure ABI 15 compatibility. The same is true for Vim/Neovim.

## Build

To build the source VSIX locally with Node.js 24:

```bash
npm ci
npx --yes @vscode/vsce@4.1.1 package
```

Install the resulting `.vsix` in VS Code. See [RELEASE.md](RELEASE.md) for publishing.

## Tests

`cargo test` parses every egglog program in [`tree-sitter-egglog/test/corpus/`](tree-sitter-egglog/test/corpus) (copied/adapted from
[egglog's test suite](https://github.com/egraphs-good/egglog/tree/main/tests)) and fails on any parse error.
The corpus includes core Egglog 3.0 and experimental syntax fixtures.

To run the tree-sitter parser on those files directly (needs the `tree-sitter` CLI):

```bash
make -C tree-sitter-egglog test
```

It compares each program's syntax tree against the expected tree in the corpus, prints a diff for any that differ, and exits non-zero if any test fails.
You can also run a single program's test with
`cd tree-sitter-egglog && tree-sitter test --include map`.

### Built-in completions

The language server offers built-in sorts and primitives without running an Egglog
executable. To check the catalog when updating it or its pinned engine revisions:

```sh
cargo fetch --locked --manifest-path tools/builtins-check/Cargo.toml
cargo run --offline --locked --manifest-path tools/builtins-check/Cargo.toml
```

The verifier checks that listed names exist, including primitives registered when
representative generic sorts are instantiated. It reports stale entries but
cannot yet discover newly registered primitives. The verifier's dependencies
are separate from the language server and the extension package.

## License

Codes are based on original [egglog](https://github.com/egraphs-good/egglog/tree/main/vscode/eggsmol-1.0.0) extension.
```text
MIT License

Copyright (c) 2022 Max Willsey

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
