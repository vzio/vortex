; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(multiline_comment) @comment
(line_string_literal) @text
(multi_line_string_literal) @text
(raw_string_literal) @text
(regex_literal) @text

(function_declaration
  name: (_) @name
  body: (_) @body) @function
(init_declaration
  "init" @name
  body: (_) @body) @function
(deinit_declaration
  "deinit" @name
  body: (_) @body) @function
(subscript_declaration
  "subscript" @name
  (computed_property
    (statements) @body) @function)

; what a property runs has a page under its name
(property_declaration
  name: (pattern
    bound_identifier: (_) @name)
  computed_value: (computed_property
    (statements) @body) @function)
(property_declaration
  name: (pattern
    bound_identifier: (_) @name)
  computed_value: (computed_property
    [
      (computed_getter
        (statements) @body)
      (computed_setter
        (statements) @body)
      (computed_modify
        (statements) @body)
    ] @function))
(property_declaration
  name: (pattern
    bound_identifier: (_) @name)
  (willset_didset_block
    [
      (willset_clause
        (statements) @body)
      (didset_clause
        (statements) @body)
    ] @function))

(lambda_literal
  (statements) @body) @function
; a closure with the name that it is given
(property_declaration
  name: (pattern
    bound_identifier: (_) @name)
  value: (lambda_literal
    (statements) @body) @function)
(call_expression
  .
  (lambda_literal
    (statements) @body)) @now

; Calls. `items[i]` is read like one and isn't.

((call_expression
  .
  (_) @called
  (call_suffix) @_arguments) @call
  (#not-match? @_arguments "^\\["))
(macro_invocation
  (simple_identifier) @called) @call

((try_expression
  (try_operator) @_try) @fail
  (#eq? @_try "try"))

; Ways out

(control_transfer_statement) @exit
((statements
  (simple_identifier) @exit)
  (#eq? @exit "fallthrough"))

; Values

(property_declaration
  value: (_)) @new
(assignment) @set

; what a block is worth, where that is all that is in it
(function_body
  (statements
    .
    [
      (additive_expression) (array_literal) (boolean_literal) (call_expression)
      (comparison_expression) (conjunction_expression) (disjunction_expression)
      (equality_expression) (integer_literal) (line_string_literal)
      (multiplicative_expression) (navigation_expression) (simple_identifier)
    ] @result
    .))
(lambda_literal
  (statements
    .
    [
      (additive_expression) (boolean_literal) (comparison_expression) (conjunction_expression)
      (disjunction_expression) (equality_expression) (multiplicative_expression)
      (navigation_expression) (simple_identifier)
    ] @result
    .))
(if_statement
  (statements
    .
    [(boolean_literal) (integer_literal) (line_string_literal) (navigation_expression) (simple_identifier)] @result
    .))
(switch_entry
  (statements
    .
    [(boolean_literal) (integer_literal) (line_string_literal) (navigation_expression) (simple_identifier)] @result
    .))

; Branches

; A block is from brace to brace, so that the head of a branch ends before it. The first block of
; an `if` is matched first; the other is that of its `else`.
(if_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  (statements)
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @if
(if_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @if
(if_statement
  (else)
  .
  "{"
  .
  [(comment) (multiline_comment)]*
  .
  (statements) @body @else)
(if_statement
  (else)
  .
  (if_statement) @else)
; `guard … else { return }`
(guard_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  (statements)
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @if
(guard_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @if

(ternary_expression
  condition: (_) @condition
  if_true: (_) @body) @if
(ternary_expression
  if_false: (_) @else)
(ternary_expression
  if_true: [(boolean_literal) (integer_literal) (line_string_literal) (navigation_expression) (simple_identifier)] @result)
(ternary_expression
  if_false: [(boolean_literal) (integer_literal) (line_string_literal) (navigation_expression) (simple_identifier)] @result)

(nil_coalescing_expression
  if_nil: (_) @maybe)
(conjunction_expression
  rhs: (_) @maybe)
(disjunction_expression
  rhs: (_) @maybe)

(switch_statement) @cases.whole
; (a case without a `@body` is what follows its colon: `fallthrough` stands beside the statements)
(switch_entry) @case
(switch_entry
  "fallthrough" @exit)

(for_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  (statements)
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @loop
(for_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @loop
(while_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  (statements)
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @loop
(while_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @loop
(repeat_while_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  (statements)
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body
  condition: (_) @condition) @loop
(repeat_while_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body
  condition: (_) @condition) @loop

(do_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  (statements)
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @try
(do_statement
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @try
(catch_block
  (statements) @body) @else
(catch_block
  "{" @body
  .
  [(comment) (multiline_comment)]*
  .
  "}" @body) @else

; what is defined in a function does nothing there
[
  (class_declaration)
  (protocol_declaration)
  (typealias_declaration)
] @definition

(statements
  [(await_expression) (try_expression)] @statement)
