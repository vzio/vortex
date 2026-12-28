; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(string) @text
(multiline_string) @text
(character) @text

(function_declaration
  name: (_) @name
  body: (_) @body) @function
; a test has a page too
(test_declaration
  [(string) (identifier)] @name
  (block) @body) @function

(call_expression
  function: (_) @called) @call
; the built-ins that do something (the others only tell a type or cast)
(builtin_function
  (builtin_identifier) @called
  (#any-of? @called
    "@atomicRmw" "@atomicStore" "@breakpoint" "@call" "@cmpxchgStrong" "@cmpxchgWeak"
    "@compileError" "@compileLog" "@memcpy" "@memmove" "@memset" "@panic" "@prefetch" "@trap")) @call
(resume_expression
  (_) @called) @call

(try_expression) @fail

; Ways out

(return_expression) @exit
(break_expression) @exit
(continue_expression) @exit
"unreachable" @exit

; Values. (The grammar reads `i += 1` as it reads `const i = 1`.)

((variable_declaration) @new
  (#match? @new "^((pub|export|extern|threadlocal|comptime)\\s+|extern\\s+\"[^\"]*\"\\s+)*(var|const)\\s"))
((variable_declaration) @set
  (#not-match? @set "^((pub|export|extern|threadlocal|comptime)\\s+|extern\\s+\"[^\"]*\"\\s+)*(var|const)\\s"))
; (`.x = 1` in an initializer has no object: it sets nothing that was there)
(assignment_expression
  left: [
    (identifier)
    (index_expression)
    (dereference_expression)
    (field_expression
      object: (_))
  ]) @set

; Branches

(if_statement
  body: (_) @body) @if
(else_clause
  alternative: (_) @body) @else
; (the grammar makes no node of an `unreachable` that is a body by itself)
(if_statement
  "unreachable" @body) @if
(switch_case
  .
  (_) @pattern
  [
    ","
    "..."
    (_)
  ]* @pattern
  "=>"
  "unreachable" @body) @case
(switch_case
  "else" @pattern
  "=>"
  "unreachable" @body) @case
; `var a: if (debug) Checked else void`
(if_type_expression
  condition: (_)
  .
  (_) @body) @if

; `if` that has a value
(if_expression
  condition: (_)
  (payload)
  .
  (_) @body) @if
(if_expression
  condition: (_) @_condition
  .
  (_) @body
  (#not-match? @_condition "^\\|")
  (#not-match? @body "^\\|")) @if
(if_expression
  "else"
  .
  (payload)
  .
  (_) @body @else)
(if_expression
  "else"
  .
  (_) @else
  (#not-match? @else "^\\|"))
(if_expression
  (_) @result
  .
  "else"
  (#match? @result "^[A-Za-z0-9_.]+$"))
(if_expression
  "else"
  .
  (_) @result
  .
  (#match? @result "^[A-Za-z0-9_.]+$"))

; what is done when it fails
(catch_expression
  "catch"
  .
  (_) @body
  (#not-match? @body "^\\|")) @try
(catch_expression
  (payload)
  .
  (_) @body) @try
; (the grammar makes no node of these)
(catch_expression
  ["null" "undefined" "unreachable"] @body) @try

(switch_expression) @cases.whole
(switch_case
  .
  (_) @pattern
  [
    ","
    "..."
    (_)
  ]* @pattern
  "=>"
  (_) @body
  .) @case
(switch_case
  "else" @pattern
  "=>"
  (_) @body
  .) @case
; a value that a case, a branch or a loop gives, where it is all that is there
(switch_case
  "=>"
  [(integer) (float) (identifier) (field_expression) (error_type) (boolean) (string)] @result
  .)
(for_expression
  "else"
  .
  [(integer) (float) (identifier) (field_expression) (boolean) (string)] @result)
(while_expression
  "else"
  .
  [(integer) (float) (identifier) (field_expression) (boolean) (string)] @result)

(binary_expression
  operator: ["and" "or" "orelse"]
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop
(while_statement
  body: (_) @body) @loop
(for_expression
  (payload)
  .
  (_) @body) @loop
; (a body that is a block, or what stands behind the condition, the payload or `: (i += 1)`)
(while_expression
  (block) @body) @loop
((while_expression
  condition: (_)
  .
  (_) @body) @loop
  (#not-match? @body "^\\|")
  (#not-match? @loop "\\)\\s*:\\s*\\("))
((while_expression
  (payload)
  .
  (_) @body) @loop
  (#not-match? @loop "\\)\\s*:\\s*\\("))
(while_expression
  ":"
  (assignment_expression)
  .
  (_) @body) @loop
; `else` of a loop: it runs when the loop ends by its condition
(for_expression
  "else"
  .
  (_) @body @else)
(while_expression
  "else"
  .
  (_) @body @else)

(defer_statement
  (_) @body) @at-end
(errdefer_statement
  (_) @body
  .) @at-end

(suspend_statement
  (_) @body) @block
(block
  (labeled_statement
    .
    (block) @body @block
    .))

; what is defined in a function does nothing there
[
  (struct_declaration)
  (enum_declaration)
  (union_declaration)
  (opaque_declaration)
  (error_set_declaration)
] @definition

(expression_statement) @statement
