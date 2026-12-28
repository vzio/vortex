; What a function does, step by step: see docs/reference/queries/steps.md.

(line_comment) @comment
(block_comment) @comment
(string_literal) @text
(character_literal) @text

(method_declaration
  name: (_) @name
  body: (_) @body) @function
(constructor_declaration
  name: (_) @name
  body: (_) @body) @function
(compact_constructor_declaration
  name: (_) @name
  body: (_) @body) @function
(lambda_expression
  body: (_) @body) @function

; a function with the name that it is given
(variable_declarator
  name: (_) @name
  value: (lambda_expression
    body: (_) @body) @function)
(assignment_expression
  left: (_) @name
  right: (lambda_expression
    body: (_) @body) @function)

(lambda_expression
  body: [
    (array_access) (binary_expression) (false) (field_access) (identifier) (instanceof_expression)
    (method_invocation) (null_literal) (object_creation_expression) (binary_integer_literal) (character_literal) (decimal_floating_point_literal) (decimal_integer_literal)
    (hex_floating_point_literal) (hex_integer_literal) (octal_integer_literal)
    (parenthesized_expression) (string_literal) (true) (unary_expression) (method_reference)
  ] @result)

; Calls

(method_invocation
  object: (_)? @called
  name: (_) @called) @call
(object_creation_expression
  type: [
    (type_identifier) @called
    (scoped_type_identifier) @called
    (generic_type
      .
      (_) @called)
  ]) @call
; `this(…)`, `super(…)`
(explicit_constructor_invocation
  constructor: (_) @called) @call

; Ways out

(return_statement) @exit
(throw_statement) @exit
(break_statement) @exit
(continue_statement) @exit
; `yield` gives a `switch` what it is worth, and leaves nothing else
(yield_statement
  (_) @result)

; Values

(local_variable_declaration
  declarator: (variable_declarator
    value: (_))) @new
(resource
  value: (_)) @new
(assignment_expression) @set
(update_expression) @set

; Branches

(if_statement
  consequence: (_) @body) @if
(if_statement
  alternative: (_) @body @else)
(ternary_expression
  condition: (_) @condition
  consequence: (_) @body) @if
(ternary_expression
  alternative: (_) @else)
(ternary_expression
  consequence: [
    (array_access) (binary_expression) (false) (field_access) (identifier) (null_literal)
    (binary_integer_literal) (character_literal) (decimal_floating_point_literal) (decimal_integer_literal)
    (hex_floating_point_literal) (hex_integer_literal) (octal_integer_literal) (string_literal) (true) (unary_expression)
  ] @result)
(ternary_expression
  alternative: [
    (array_access) (binary_expression) (false) (field_access) (identifier) (null_literal)
    (binary_integer_literal) (character_literal) (decimal_floating_point_literal) (decimal_integer_literal)
    (hex_floating_point_literal) (hex_integer_literal) (octal_integer_literal) (string_literal) (true) (unary_expression)
  ] @result)

(switch_rule
  (expression_statement
    [
      (array_access) (binary_expression) (false) (field_access) (identifier) (null_literal)
      (binary_integer_literal) (character_literal) (decimal_floating_point_literal) (decimal_integer_literal)
    (hex_floating_point_literal) (hex_integer_literal) (octal_integer_literal) (string_literal) (true) (unary_expression)
    ] @result))

(switch_expression) @cases
; one with a `default`, and one whose value is used, always has a case
(switch_expression
  body: (switch_block
    [
      (switch_block_statement_group
        (switch_label
          "default"))
      (switch_rule
        (switch_label
          "default"))
    ])) @cases.whole
(return_statement
  (switch_expression) @cases.whole)
(variable_declarator
  value: (switch_expression) @cases.whole)
; The statements of a case from the first to the last: a `*` would try every choice of them.
(switch_block_statement_group
  (switch_label) @pattern
  .
  ":"
  .
  (_) @body
  (_) @body
  .) @case
(switch_block_statement_group
  (switch_label) @pattern
  .
  ":"
  .
  (_) @body
  .) @case
(switch_block_statement_group
  (switch_label) @pattern
  .
  ":"
  .) @case
; (the last one has nothing to go on into)
(switch_block
  (switch_block_statement_group) @case.falls
  .
  [(line_comment) (block_comment)]*
  .
  (switch_block_statement_group))
(switch_rule
  (switch_label) @pattern
  (_) @body) @case
(binary_expression
  operator: ["&&" "||"]
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop
(enhanced_for_statement
  body: (_) @body) @loop
(while_statement
  body: (_) @body) @loop
(do_statement
  body: (_) @body
  condition: (_) @condition) @loop

(try_statement
  body: (_) @body) @try
(try_with_resources_statement
  body: (_) @body) @try
(catch_clause
  body: (_) @body) @else
(finally_clause
  (block) @body) @else

(synchronized_statement
  body: (_) @body) @block
(block
  (block) @body @block)

[
  (class_declaration)
  (record_declaration)
  (interface_declaration)
  (enum_declaration)
] @definition

(expression_statement) @statement
; its row says that it is a check, not only what is called in it
(assert_statement) @statement
