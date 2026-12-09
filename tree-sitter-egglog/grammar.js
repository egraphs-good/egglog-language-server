// This grammar is one to one translation with few exceptions from original Egglog grammar
// https://github.com/egraphs-good/egglog/blob/main/src/ast/parse.rs (egglog 3.0)

// Its licence is as follows:
/*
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
*/

const list = ($, item) => seq($.lparen, repeat(item), $.rparen);
const type = ($) =>
  choice(alias($.ident, $.type), alias($._numeric_symbol, $.type));

export default grammar({
  name: "egglog",

  extras: ($) => [$.comment, $.ws],

  word: ($) => $.ident,

  rules: {
    source_file: ($) => repeat($.command),

    comment: ($) => token(seq(";", /.*/)),
    ws: ($) => token(/\s+/),

    lparen: ($) => "(",
    rparen: ($) => ")",

    // This isn't a valid egglog command, but it's used to handle partial parsing
    top_parens: ($) => seq($.lparen, $.rparen),

    command: ($) =>
      choice(
        $.top_parens,
        // (sort <name>)
        // (sort <name> (<container sort> <argument sort>*) <option>*)
        // (sort <name> <option>*)
        seq(
          $.lparen,
          "sort",
          $._name,
          optional($.container_sort),
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "datatype", $._name, repeat($.variant), $.rparen),
        seq($.lparen, "datatype*", repeat($.subdatatype), $.rparen),
        seq($.lparen, "function", $._name, $.schema, repeat($.option), $.rparen),
        seq(
          $.lparen,
          "constructor",
          $._name,
          $.schema,
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "relation", $._name, list($, type($)), $.rparen),
        seq($.lparen, "ruleset", $._name, $.rparen),
        seq(
          $.lparen,
          "unstable-combined-ruleset",
          field("name", $._name),
          repeat($._name),
          $.rparen
        ),
        seq(
          $.lparen,
          "rule",
          list($, $.fact),
          list($, $.action),
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "rewrite", $.expr, $.expr, repeat($.option), $.rparen),
        seq($.lparen, "birewrite", $.expr, $.expr, repeat($.option), $.rparen),
        seq(
          $.lparen,
          "run",
          optional($._name),
          $.unum,
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "run-schedule", repeat($.schedule), $.rparen),
        seq($.lparen, "extract", $.expr, optional($.expr), $.rparen),
        seq($.lparen, "check", repeat($.fact), $.rparen),
        seq($.lparen, "prove", repeat($.fact), $.rparen),
        seq($.lparen, "prove-exists", $._name, $.rparen),
        seq($.lparen, "push", optional($.unum), $.rparen),
        seq($.lparen, "pop", optional($.unum), $.rparen),
        seq($.lparen, "print-stats", repeat($.option), $.rparen),
        seq(
          $.lparen,
          "print-function",
          $._name,
          optional($.unum),
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "print-size", optional($._name), $.rparen),
        seq($.lparen, "input", $._name, $.string, $.rparen),
        seq($.lparen, "output", $.string, repeat($.expr), $.rparen),
        seq($.lparen, "include", $.string, $.rparen),
        seq($.lparen, "fail", $.command, $.rparen),
        $.action
      ),

    // `:when` and `:until` take facts; every other option takes expressions.
    option: ($) =>
      choice(
        seq(":when", list($, $.fact)),
        seq(":until", repeat($.fact)),
        seq($.attribute, repeat($.expr))
      ),

    attribute: ($) => /:[^\s();"]*/,

    container_sort: ($) => seq($.lparen, type($), repeat($.expr), $.rparen),

    subdatatype: ($) =>
      choice(
        seq($.lparen, "sort", $._name, $.container_sort, $.rparen),
        seq($.lparen, $._name, repeat($.variant), $.rparen)
      ),

    schedule: ($) =>
      choice(
        seq($.lparen, "saturate", repeat($.schedule), $.rparen),
        seq($.lparen, "seq", repeat($.schedule), $.rparen),
        seq($.lparen, "repeat", $.unum, repeat($.schedule), $.rparen),
        seq($.lparen, "run", optional($._name), repeat($.option), $.rparen),
        $._name
      ),

    action: ($) =>
      choice(
        seq($.lparen, "let", $._name, $.expr, $.rparen),
        seq($.lparen, "set", $.callexpr, $.expr, $.rparen),
        seq($.lparen, "delete", $.callexpr, $.rparen),
        seq($.lparen, "subsume", $.callexpr, $.rparen),
        seq($.lparen, "union", $.expr, $.expr, $.rparen),
        seq($.lparen, "panic", $.string, $.rparen),
        $.callexpr
      ),

    fact: ($) =>
      choice(seq($.lparen, "=", $.expr, $.expr, $.rparen), $.callexpr),

    schema: ($) => seq(list($, type($)), type($)),

    expr: ($) => choice($.literal, $._name, $.callexpr),

    literal: ($) => choice($.unit, $.bool, $.num, $.f64, $.string),

    callexpr: ($) => seq($.lparen, $._name, repeat($.expr), $.rparen),

    variant: ($) =>
      seq($.lparen, $._name, repeat(type($)), repeat($.option), $.rparen),

    unit: ($) => seq($.lparen, $.rparen),
    bool: ($) => choice("true", "false"),
    num: ($) => token(prec(2, /[+-]?[0-9]+/)),
    unum: ($) => token(prec(2, /[0-9]+/)),
    f64: ($) =>
      choice(
        "NaN",
        "inf",
        "-inf",
        token(
          prec(
            2,
            /[+-]?(([0-9]+\.[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?|[0-9]+[eE][+-]?[0-9]+)/
          )
        )
      ),
    // Any atom that is not a number, string or option key. Matches egglog's
    // s-expression lexer, so `$global`, `?var`, `vec-of`, `<=`, `2x` etc. are all identifiers.
    // Used wherever a name is expected; both forms appear in the tree as `ident`.
    _name: ($) => choice($.ident, alias($._numeric_symbol, $.ident)),
    // Atoms that cannot start a number. This is the `word` token, so keywords are
    // extracted from it, and error recovery reports a missing name as `(MISSING ident)`.
    ident: ($) => /[^\s();":0-9][^\s();"]*/,
    // Atoms that start like a number (`2x`, `-5x`, `0x10`, `1e`). It needs a non-digit so a
    // bare integer in a name-only slot like `(sort 2)` is still an error. It shares num/f64's
    // precedence so the longest match wins; on a tie (`2`, `2e2`) num/f64 win because
    // they are defined earlier. Like egglog: an atom that parses as a number is a number.
    _numeric_symbol: ($) => token(prec(2, /[+-]?\.?[0-9]+[^\s();"0-9][^\s();"]*/)),
    string: ($) => token(seq('"', repeat(choice(/[^"\\]/, /\\./)), '"')),
  },
});
