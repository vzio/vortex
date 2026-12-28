; What a function does, step by step: see docs/reference/queries/steps.md.

(line_comment) @comment
(multiline_comment) @comment
(string_literal) @text
(character_literal) @text

(function_declaration
  (simple_identifier) @name
  (function_body) @body) @function
(secondary_constructor
  "constructor" @name
  (constructor_delegation_call) @body
  (statements)? @body) @function
(secondary_constructor
  "constructor" @name
  (statements) @body) @function
(anonymous_initializer
  "init" @name
  (statements) @body) @function
(getter
  "get" @name
  (function_body) @body) @function
(setter
  "set" @name
  (function_body) @body) @function
(anonymous_function
  (function_body) @body) @function
(lambda_literal
  (statements) @body) @function

; a function with the name that it is given
(property_declaration
  (variable_declaration
    (simple_identifier) @name)
  (lambda_literal
    (statements) @body) @function)
(value_argument
  (simple_identifier) @name
  "="
  (lambda_literal
    (statements) @body) @function)

(function_body
  .
  "="
  .
  (_) @result)
(lambda_literal
  (statements
    [
    (additive_expression) (as_expression) (boolean_literal) (call_expression) (character_literal)
    (check_expression) (collection_literal) (comparison_expression) (conjunction_expression)
    (disjunction_expression) (elvis_expression) (equality_expression) (hex_literal)
    (indexing_expression) (infix_expression) (integer_literal) (long_literal)
    (multiplicative_expression) (navigation_expression) (null_literal) (parenthesized_expression)
    (range_expression) (real_literal) (simple_identifier) (string_literal) (this_expression)
  ] @result
    .))
(control_structure_body
  .
  [
    (additive_expression) (as_expression) (boolean_literal) (call_expression) (character_literal)
    (check_expression) (collection_literal) (comparison_expression) (conjunction_expression)
    (disjunction_expression) (elvis_expression) (equality_expression) (hex_literal)
    (indexing_expression) (infix_expression) (integer_literal) (long_literal)
    (multiplicative_expression) (navigation_expression) (null_literal) (parenthesized_expression)
    (range_expression) (real_literal) (simple_identifier) (string_literal) (this_expression)
  ] @result
  .)

; Calls. `object : Hook { … }` reads as a call, and is none.

(call_expression
  .
  [
    (simple_identifier) (navigation_expression) (call_expression) (indexing_expression)
    (parenthesized_expression)
  ] @called
  (call_suffix)) @call
(constructor_delegation_call
  ["this" "super"] @called) @call

; What the standard library runs at once: the lambda of `let`, `apply`, `forEach` and the like
(call_expression
  [
    (simple_identifier) @_name
    (navigation_expression
      (navigation_suffix
        (simple_identifier) @_name) .)
    (call_expression
      .
      (simple_identifier) @_name)
  ]
  (call_suffix
    (annotated_lambda
      (lambda_literal
        (statements) @body) @now))
  (#any-of? @_name
    "also" "apply" "buildList" "buildMap" "buildSet" "buildString" "coroutineScope" "forEach"
    "forEachIndexed" "let" "repeat" "run" "runBlocking" "runCatching" "synchronized" "use" "with"
    "withContext" "withLock"))

; Ways out

(jump_expression) @exit

; Values

(property_declaration
  "=") @new
(property_declaration
  (property_delegate)) @new
(variable_declaration
  [(user_type) (nullable_type) (function_type)] @type)
(assignment) @set
(postfix_expression
  ["++" "--"]) @set
(prefix_expression
  ["++" "--"]) @set

; Branches

(if_expression
  consequence: (_) @body) @if
(if_expression
  alternative: (_) @body @else)

(when_expression) @cases
; one with an `else`, and one whose value is used, always has a case
(when_expression
  (when_entry
    "else")) @cases.whole
(property_declaration
  (when_expression) @cases.whole)
(function_body
  (when_expression) @cases.whole)
(when_entry
  .
  (when_condition) @pattern
  .
  "->"
  (control_structure_body) @body) @case
(when_entry
  .
  (when_condition) @pattern
  (_) @pattern
  .
  "->"
  (control_structure_body) @body) @case
(when_entry
  "else" @pattern
  (control_structure_body) @body) @case

(elvis_expression
  "?:"
  .
  (_) @maybe)
(conjunction_expression
  "&&"
  .
  (_) @maybe)
(disjunction_expression
  "||"
  .
  (_) @maybe)

(for_statement
  (control_structure_body) @body) @loop
(while_statement
  (control_structure_body) @body) @loop
(do_while_statement
  (control_structure_body) @body
  .
  (_) @condition
  .
  ")" @condition) @loop

(try_expression
  (statements) @body) @try
(try_expression
  .
  "{"
  .
  [(line_comment) (multiline_comment)]*
  .
  "}" @body) @try
(catch_block
  (statements) @body) @else
(catch_block
  "{"
  .
  [(line_comment) (multiline_comment)]*
  .
  "}" @body) @else
(finally_block
  (statements) @body) @else
(finally_block
  "{"
  .
  [(line_comment) (multiline_comment)]*
  .
  "}" @body) @else

[
  (class_declaration)
  (object_declaration)
  (type_alias)
] @definition
