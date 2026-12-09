# egglog language server

A language server and VScode extension for [egglog](https://github.com/egraphs-good/egglog).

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

## Prerequisites

- rust 1.90 or newer
- cargo
- egglog 3.0 or newer: `cargo install egglog`
- `npm install -g @vscode/vsce`

To make this extension fully functional, you need to
install the `egglog` command on your $PATH.

Additionally, this project uses tree-sitter ABI 15, so any use of the Python, Go, Node, or Rust bindings must ensure ABI 15 compatibility. The same is true for Vim/Neovim.

## Build

Install from [Marketplace](https://marketplace.visualstudio.com/items?itemName=hatookov.egglog-language). Or

```bash
npm i
vsce package
```

and install .vsix file to your vscode.

## Tests

`cargo test` parses every egglog program in [`tree-sitter-egglog/test/corpus/`](tree-sitter-egglog/test/corpus) (copied/adapted from
[egglog's test suite](https://github.com/egraphs-good/egglog/tree/main/tests)) and fails on any parse error.
Between them, these files use every egglog 3.0 command, action, schedule and option keyword.

To run the tree-sitter parser on those files directly (needs the `tree-sitter` CLI):

```bash
make -C tree-sitter-egglog test
```

It compares each program's syntax tree against the expected tree in the corpus, prints a diff for any that differ, and exits non-zero if any test fails.
You can also run a single program's test with
`cd tree-sitter-egglog && tree-sitter test --include map`.

### Note

Language server will be compiled at first time you open an egglog file. It may take a while.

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
