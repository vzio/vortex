; What a function does, step by step: see docs/reference/queries/steps.md.

(line_comment) @comment
(block_comment) @comment
(string_literal) @text
(raw_string_literal) @text
(char_literal) @text

(function_item
  name: (_) @name
  body: (_) @body) @function
(closure_expression
  body: (_) @body) @function
(async_block
  (block) @body) @function

; Calls. What begins with a capital makes a value: `Some(it)`.

(call_expression
  function: [
    (identifier) @called
    (scoped_identifier
      name: (identifier) @_name) @called
    (field_expression) @called
    (generic_function
      function: (_) @called)
  ]
  (#not-match? @called "(^|::)[A-Z][A-Za-z0-9_]*$")) @call
(call_expression
  function: [
    (parenthesized_expression)
    (index_expression)
    (call_expression)
  ] @called) @call
(macro_invocation
  macro: (_) @called) @call

(try_expression) @fail

; Ways out

(return_expression) @exit
(break_expression) @exit
(continue_expression) @exit

; Values

(let_declaration
  !alternative) @new
(let_declaration
  type: (_) @type)
(const_item) @new
(static_item) @new
(assignment_expression) @set
(compound_assignment_expr) @set

; What a block is worth

(block
  [
    (array_expression) (await_expression) (binary_expression) (boolean_literal) (call_expression)
    (char_literal) (closure_expression) (field_expression) (float_literal) (generic_function)
    (identifier) (index_expression) (integer_literal) (macro_invocation)
    (parenthesized_expression) (range_expression) (raw_string_literal) (reference_expression)
    (scoped_identifier) (self) (string_literal) (struct_expression) (try_expression)
    (tuple_expression) (type_cast_expression) (unary_expression) (unit_expression)
  ] @result
  .)
(match_arm
  value: [
    (array_expression) (await_expression) (binary_expression) (boolean_literal) (call_expression)
    (char_literal) (closure_expression) (field_expression) (float_literal) (generic_function)
    (identifier) (index_expression) (integer_literal) (macro_invocation)
    (parenthesized_expression) (range_expression) (raw_string_literal) (reference_expression)
    (scoped_identifier) (self) (string_literal) (struct_expression) (try_expression)
    (tuple_expression) (type_cast_expression) (unary_expression) (unit_expression)
  ] @result)
(closure_expression
  body: [
    (array_expression) (await_expression) (binary_expression) (boolean_literal) (call_expression)
    (char_literal) (closure_expression) (field_expression) (float_literal) (generic_function)
    (identifier) (index_expression) (integer_literal) (macro_invocation)
    (parenthesized_expression) (range_expression) (raw_string_literal) (reference_expression)
    (scoped_identifier) (self) (string_literal) (struct_expression) (try_expression)
    (tuple_expression) (type_cast_expression) (unary_expression) (unit_expression)
  ] @result)

; Branches

(if_expression
  consequence: (_) @body) @if
(else_clause
  (_) @body) @else
; `let Some(it) = found else { return }`
(let_declaration
  alternative: (_) @body) @if
(match_expression) @cases.whole
(match_arm
  pattern: (_) @pattern
  value: (_) @body) @case
(binary_expression
  operator: ["&&" "||"]
  right: (_) @maybe)

(for_expression
  body: (_) @body) @loop
(while_expression
  body: (_) @body) @loop
(loop_expression
  body: (_) @body) @loop

(unsafe_block
  (block) @body) @block
(block
  (block) @body @block)
(expression_statement
  (block) @body @block)

; `#[cfg(unix)]` over a statement
((attribute_item
  (attribute
    (identifier) @_attribute)) @compiled
  .
  (attribute_item)*
  .
  [
    (expression_statement)
    (let_declaration)
    (macro_invocation)
    (function_item)
    (const_item)
    (match_arm)
    (block)
  ] @body
  (#eq? @_attribute "cfg"))

; what is defined in a function does nothing there
[
  (impl_item)
  (struct_item)
  (enum_item)
  (union_item)
  (trait_item)
  (mod_item)
  (macro_definition)
  (use_declaration)
] @definition

(expression_statement) @statement
(call_expression
  function: (parenthesized_expression
    (closure_expression
      body: (_) @body))) @now
