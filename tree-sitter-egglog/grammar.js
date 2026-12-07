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
const type = ($) => alias($.ident, $.type);

module.exports = grammar({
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
          $.ident,
          optional($.container_sort),
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "datatype", $.ident, repeat($.variant), $.rparen),
        seq($.lparen, "datatype*", repeat($.subdatatype), $.rparen),
        seq($.lparen, "function", $.ident, $.schema, repeat($.option), $.rparen),
        seq(
          $.lparen,
          "constructor",
          $.ident,
          $.schema,
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "relation", $.ident, list($, type($)), $.rparen),
        seq($.lparen, "ruleset", $.ident, $.rparen),
        seq(
          $.lparen,
          "unstable-combined-ruleset",
          field("name", $.ident),
          repeat($.ident),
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
          optional($.ident),
          $.unum,
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "run-schedule", repeat($.schedule), $.rparen),
        seq($.lparen, "extract", $.expr, optional($.expr), $.rparen),
        seq($.lparen, "check", repeat($.fact), $.rparen),
        seq($.lparen, "prove", repeat($.fact), $.rparen),
        seq($.lparen, "prove-exists", $.ident, $.rparen),
        seq($.lparen, "push", optional($.unum), $.rparen),
        seq($.lparen, "pop", optional($.unum), $.rparen),
        seq($.lparen, "print-stats", repeat($.option), $.rparen),
        seq(
          $.lparen,
          "print-function",
          $.ident,
          optional($.unum),
          repeat($.option),
          $.rparen
        ),
        seq($.lparen, "print-size", optional($.ident), $.rparen),
        seq($.lparen, "input", $.ident, $.string, $.rparen),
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
        seq($.lparen, "sort", $.ident, $.container_sort, $.rparen),
        seq($.lparen, $.ident, repeat($.variant), $.rparen)
      ),

    schedule: ($) =>
      choice(
        seq($.lparen, "saturate", repeat($.schedule), $.rparen),
        seq($.lparen, "seq", repeat($.schedule), $.rparen),
        seq($.lparen, "repeat", $.unum, repeat($.schedule), $.rparen),
        seq($.lparen, "run", optional($.ident), repeat($.option), $.rparen),
        $.ident
      ),

    action: ($) =>
      choice(
        seq($.lparen, "let", $.ident, $.expr, $.rparen),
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

    expr: ($) => choice($.literal, $.ident, $.callexpr),

    literal: ($) => choice($.unit, $.bool, $.num, $.f64, $.string),

    callexpr: ($) => seq($.lparen, $.ident, repeat($.expr), $.rparen),

    variant: ($) =>
      seq($.lparen, $.ident, repeat(type($)), repeat($.option), $.rparen),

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
    // s-expression lexer, so `$global`, `?var`, `vec-of`, `<=` etc. are all identifiers.
    ident: ($) => /[^\s();":0-9][^\s();"]*/,
    string: ($) => token(seq('"', repeat(choice(/[^"\\]/, /\\./)), '"')),
  },
});
