[(lparen) (rparen)] @punctuation.bracket
["sort" "datatype" "datatype*" "function" "constructor" "relation" "ruleset" "unstable-combined-ruleset" "rule" "rewrite" "birewrite" "run" "run-schedule" "extract" "check" "prove" "prove-exists" "push" "pop" "print-stats" "print-function" "print-size" "input" "output" "include" "fail"] @keyword
["saturate" "seq" "repeat" "let" "set" "delete" "subsume" "union" "panic"] @keyword
["for" "with-ruleset" "with-dynamic-cost" "let-scheduler" "run-with" "eval" "multi-extract" "keep-best" "print-table-stats" "primitive" "effsafe-regions" "set-cost" "set-effectful" "unstable-fresh!"] @keyword
(fact ("=" @keyword))
[":when" ":until" ":regions" ":extractor" (attribute)] @attribute

(comment) @comment
(callexpr ((ident) @function))

(command ("sort" (ident) @type))
(command ("datatype" (ident) @type))
(subdatatype ((ident) @type))
(command ("relation" (ident) @function))
(command ("function" (ident) @function))
(command ("constructor" (ident) @function))
(variant ((ident) @function))

[(num) (unum) (f64)] @number
(bool) @keyword
(string) @string
(type) @type
(ident) @variable

(command ("primitive" (ident) @function))
(command ("let-scheduler" (ident) @variable))
(scheduler_expr (ident) @function)
