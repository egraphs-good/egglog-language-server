//! Conversion between byte offsets (what tree-sitter uses) and LSP positions.
//!
//! Tree-sitter reports columns in bytes, while LSP positions count UTF-16 code
//! units by default. The two only agree on ASCII text, so every position that
//! crosses the boundary must go through this module.

use tower_lsp::lsp_types::Position;
use tree_sitter::Point;

/// Byte offsets of the start of each line of a source text.
///
/// Lines are separated by `\n`; a `\r` immediately before it is treated as part
/// of the line terminator, never as line content.
#[derive(Debug, Clone)]
pub struct LineIndex {
    line_starts: Vec<usize>,
}

impl LineIndex {
    pub fn new(src: &str) -> Self {
        let line_starts = std::iter::once(0)
            .chain(src.match_indices('\n').map(|(i, _)| i + 1))
            .collect();
        Self { line_starts }
    }

    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    /// Byte range of the contents of `line`, excluding its terminator.
    pub fn line_range(&self, src: &str, line: usize) -> std::ops::Range<usize> {
        let start = self.line_starts[line];
        let mut end = self
            .line_starts
            .get(line + 1)
            .map_or(src.len(), |next| next - 1);
        if src[start..end].ends_with('\r') {
            end -= 1;
        }
        start..end
    }

    /// The line containing byte `offset`.
    pub fn line_of(&self, offset: usize) -> usize {
        self.line_starts.partition_point(|&s| s <= offset) - 1
    }

    /// LSP position (UTF-16 column) of byte `offset`.
    pub fn position(&self, src: &str, offset: usize) -> Position {
        let offset = floor_char_boundary(src, offset.min(src.len()));
        let line = self.line_of(offset);
        let range = self.line_range(src, line);
        let end = offset.clamp(range.start, range.end);
        Position {
            line: line as u32,
            character: utf16_len(&src[range.start..end]),
        }
    }

    /// Byte offset of an LSP position. Positions past the end of a line clamp to
    /// the end of that line; lines past the end of the text clamp to its end.
    pub fn offset(&self, src: &str, pos: Position) -> usize {
        let line = pos.line as usize;
        if line >= self.line_count() {
            return src.len();
        }
        let range = self.line_range(src, line);
        let mut units = 0;
        for (i, c) in src[range.clone()].char_indices() {
            if units >= pos.character {
                return range.start + i;
            }
            units += c.len_utf16() as u32;
        }
        range.end
    }

    /// Tree-sitter point (byte column) of byte `offset`.
    pub fn point(&self, offset: usize) -> Point {
        let line = self.line_of(offset);
        Point {
            row: line,
            column: offset - self.line_starts[line],
        }
    }
}

pub fn utf16_len(s: &str) -> u32 {
    s.chars().map(|c| c.len_utf16() as u32).sum()
}

fn floor_char_boundary(src: &str, mut offset: usize) -> usize {
    while !src.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(line: u32, character: u32) -> Position {
        Position { line, character }
    }

    #[test]
    fn ascii_round_trip() {
        let src = "(let x 1)\n(let y 2)\n";
        let idx = LineIndex::new(src);
        assert_eq!(idx.position(src, 0), pos(0, 0));
        assert_eq!(idx.position(src, 10), pos(1, 0));
        assert_eq!(idx.position(src, 15), pos(1, 5));
        assert_eq!(idx.offset(src, pos(1, 5)), 15);
        assert_eq!(idx.position(src, src.len()), pos(2, 0));
    }

    #[test]
    fn utf16_columns() {
        // "😃" is 4 bytes in UTF-8 and 2 units in UTF-16; "é" is 2 bytes and 1 unit.
        let src = "(\"😃\" é x)";
        let idx = LineIndex::new(src);
        let x = src.find('x').unwrap();
        assert_eq!(x, 11);
        assert_eq!(idx.position(src, x), pos(0, 8));
        assert_eq!(idx.offset(src, pos(0, 8)), x);
        assert_eq!(idx.point(x), Point { row: 0, column: 11 });
    }

    #[test]
    fn clamps_out_of_range() {
        let src = "ab\r\ncd";
        let idx = LineIndex::new(src);
        assert_eq!(idx.line_range(src, 0), 0..2);
        assert_eq!(idx.offset(src, pos(0, 99)), 2);
        assert_eq!(idx.offset(src, pos(9, 0)), src.len());
        // The `\r` of a CRLF is not line content.
        assert_eq!(idx.position(src, 2), pos(0, 2));
        assert_eq!(idx.position(src, 3), pos(0, 2));
    }
}
