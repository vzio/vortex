; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(string_literal) @text
(verbatim_string_literal) @text
(raw_string_literal) @text
(interpolated_string_expression) @text
(character_literal) @text

(method_declaration
  name: (_) @name
  body: (_) @body) @function
(local_function_statement
  name: (_) @name
  body: (_) @body) @function
; (the call of `base(…)` or `this(…)` stands before the braces, and runs with them)
(constructor_declaration
  name: (_) @name
  (constructor_initializer) @body
  body: (_) @body) @function
(constructor_declaration
  name: (_) @name
  body: (_) @body) @function
(destructor_declaration
  name: (_) @name
  body: (_) @body) @function
(operator_declaration
  operator: _ @name
  body: (_) @body) @function
(accessor_declaration
  name: _ @name
  body: (_) @body) @function
(property_declaration
  name: (_) @name
  value: (arrow_expression_clause) @body) @function
(lambda_expression
  body: (_) @body) @function
(anonymous_method_expression
  (block) @body) @function

; a function with the name that it is given
(variable_declarator
  name: (_) @name
  (lambda_expression
    body: (_) @body) @function)
(assignment_expression
  left: (_) @name
  right: (lambda_expression
    body: (_) @body) @function)

; What a body that is one expression is worth

(arrow_expression_clause
  [
      (binary_expression) (boolean_literal) (cast_expression) (character_literal)
      (conditional_access_expression) (element_access_expression) (identifier) (integer_literal)
      (interpolated_string_expression) (invocation_expression) (is_pattern_expression)
      (member_access_expression) (null_literal) (object_creation_expression)
      (parenthesized_expression) (prefix_unary_expression) (real_literal) (string_literal)
      (tuple_expression) (await_expression)
    ] @result)
(lambda_expression
  body: [
      (binary_expression) (boolean_literal) (cast_expression) (character_literal)
      (conditional_access_expression) (element_access_expression) (identifier) (integer_literal)
      (interpolated_string_expression) (invocation_expression) (is_pattern_expression)
      (member_access_expression) (null_literal) (object_creation_expression)
      (parenthesized_expression) (prefix_unary_expression) (real_literal) (string_literal)
      (tuple_expression) (await_expression)
    ] @result)
(switch_expression_arm
  "=>"
  [
      (binary_expression) (boolean_literal) (cast_expression) (character_literal)
      (conditional_access_expression) (element_access_expression) (identifier) (integer_literal)
      (interpolated_string_expression) (invocation_expression) (is_pattern_expression)
      (member_access_expression) (null_literal) (object_creation_expression)
      (parenthesized_expression) (prefix_unary_expression) (real_literal) (string_literal)
      (tuple_expression) (await_expression)
    ] @result)
(conditional_expression
  consequence: [
      (binary_expression) (boolean_literal) (cast_expression) (character_literal)
      (conditional_access_expression) (element_access_expression) (identifier) (integer_literal)
      (interpolated_string_expression) (invocation_expression) (is_pattern_expression)
      (member_access_expression) (null_literal) (object_creation_expression)
      (parenthesized_expression) (prefix_unary_expression) (real_literal) (string_literal)
      (tuple_expression) (await_expression)
    ] @result)
(conditional_expression
  alternative: [
      (binary_expression) (boolean_literal) (cast_expression) (character_literal)
      (conditional_access_expression) (element_access_expression) (identifier) (integer_literal)
      (interpolated_string_expression) (invocation_expression) (is_pattern_expression)
      (member_access_expression) (null_literal) (object_creation_expression)
      (parenthesized_expression) (prefix_unary_expression) (real_literal) (string_literal)
      (tuple_expression) (await_expression)
    ] @result)

; Calls

(invocation_expression
  function: (_) @called) @call
(object_creation_expression
  type: [
    (identifier) @called
    (qualified_name) @called
    (alias_qualified_name) @called
    (nullable_type) @called
    (predefined_type) @called
    (generic_name
      (identifier) @called)
  ]) @call
(implicit_object_creation_expression
  "new" @called) @call
(constructor_initializer
  ["base" "this"] @called) @call

; Ways out

(return_statement) @exit
(throw_statement) @exit
(throw_expression) @exit
(break_statement) @exit
(continue_statement) @exit
(goto_statement) @exit
(yield_statement
  "break") @exit

; Values

(local_declaration_statement
  (variable_declaration
    (variable_declarator
      "="))) @new
(for_statement
  initializer: (variable_declaration
    (variable_declarator
      "=")) @new)
(using_statement
  (variable_declaration) @new)
(assignment_expression) @set
(postfix_unary_expression
  ["++" "--"]) @set
(prefix_unary_expression
  ["++" "--"]) @set
; it gives one to whoever asks, and goes on when that one wants more
(yield_statement
  "return") @set

; Branches

(if_statement
  consequence: (_) @body) @if
(if_statement
  alternative: (_) @body @else)
; (`this` is a word and no node of its own: `_` takes it too)
(conditional_expression
  condition: (_) @condition
  consequence: _ @body) @if
(conditional_expression
  alternative: _ @else)

(switch_statement) @cases
(switch_statement
  body: (switch_body
    (switch_section
      "default"))) @cases.whole
; The statements of a case from the first to the last: a `*` would try every choice of them.
(switch_section
  ":"
  .
  (comment)*
  .
  (statement) @body
  (statement) @body
  .) @case
(switch_section
  ":"
  .
  (comment)*
  .
  (statement) @body
  .) @case
; a label with nothing of its own goes on to what follows it
(switch_section
  ":"
  .
  (comment)*
  .) @case.falls
(switch_expression) @cases.whole
(switch_expression_arm
  .
  (_) @pattern
  .
  "=>"
  (_) @body) @case
(switch_expression_arm
  (when_clause) @pattern
  .
  "=>"
  (_) @body) @case

(binary_expression
  operator: ["&&" "||" "??"]
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop
(foreach_statement
  body: (_) @body) @loop
(while_statement
  body: (_) @body) @loop
(do_statement
  body: (_) @body
  condition: (_) @condition
  .
  ")" @condition) @loop

(try_statement
  body: (_) @body) @try
(catch_clause
  body: (_) @body) @else
(finally_clause
  (block) @body) @else

(using_statement
  body: (_) @body) @block
(lock_statement
  (_)
  (statement) @body) @block
(fixed_statement
  (statement) @body) @block
(checked_statement
  (block) @body) @block
(unsafe_statement
  (block) @body) @block
(block
  (block) @body @block)

; `#if`: what is there only in some builds
(preproc_if
  condition: (_)
  .
  (_) @body
  .
  alternative: (_)) @compiled
(preproc_if
  condition: (_)
  .
  (_) @body
  (_) @body
  .
  alternative: (_)) @compiled
(preproc_if
  !alternative
  condition: (_)
  .
  (_) @body
  .) @compiled
(preproc_if
  !alternative
  condition: (_)
  .
  (_) @body
  (_) @body
  .) @compiled
(preproc_elif
  condition: (_)
  .
  (_) @body) @else
(preproc_else
  .
  (_) @body
  .) @else
(preproc_else
  .
  (_) @body
  (_) @body
  .) @else

(expression_statement) @statement
