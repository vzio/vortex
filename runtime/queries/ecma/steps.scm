; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(string) @text
(template_string) @text
(regex) @text

(function_declaration
  name: (_) @name
  body: (_) @body) @function
(generator_function_declaration
  name: (_) @name
  body: (_) @body) @function
(function_expression
  body: (_) @body) @function
(generator_function
  body: (_) @body) @function
(method_definition
  name: (_) @name
  body: (_) @body) @function
(arrow_function
  body: (_) @body) @function

; a function with the name that it is given
(variable_declarator
  name: (identifier) @name
  value: [
    (arrow_function
      body: (_) @body)
    (function_expression
      body: (_) @body)
  ] @function)
(assignment_expression
  left: (_) @name
  right: [
    (arrow_function
      body: (_) @body)
    (function_expression
      body: (_) @body)
  ] @function)
(pair
  key: (_) @name
  value: [
    (arrow_function
      body: (_) @body)
    (function_expression
      body: (_) @body)
  ] @function)

(arrow_function
  body: [
    (array) (await_expression) (binary_expression) (call_expression) (false) (identifier)
    (member_expression) (new_expression) (null) (number) (object) (parenthesized_expression)
    (string) (subscript_expression) (template_string) (true) (unary_expression) (undefined)
  ] @result)

(call_expression
  function: (_) @called) @call
(new_expression
  constructor: (_) @called) @call

; Ways out

(return_statement) @exit
(throw_statement) @exit
(break_statement) @exit
(continue_statement) @exit

; Values

(lexical_declaration
  (variable_declarator
    value: (_))) @new
(variable_declaration
  (variable_declarator
    value: (_))) @new
(assignment_expression) @set
(augmented_assignment_expression) @set
(update_expression) @set
(unary_expression
  operator: "delete") @set
; it gives one to whoever asks, and goes on when that one wants more
(yield_expression) @set

; Branches

(if_statement
  consequence: (_) @body) @if
(else_clause
  (_) @body) @else
(ternary_expression
  condition: (_) @condition
  consequence: (_) @body) @if
(ternary_expression
  alternative: (_) @else)
(ternary_expression
  consequence: [
    (array) (binary_expression) (false) (identifier) (member_expression) (null) (number) (object)
    (string) (subscript_expression) (template_string) (true) (unary_expression) (undefined)
  ] @result)
(ternary_expression
  alternative: [
    (array) (binary_expression) (false) (identifier) (member_expression) (null) (number) (object)
    (string) (subscript_expression) (template_string) (true) (unary_expression) (undefined)
  ] @result)
(switch_statement) @cases
(switch_case
  value: (_) @pattern) @case.falls
(switch_default) @case.falls
(binary_expression
  operator: ["&&" "||" "??"]
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop
(for_in_statement
  body: (_) @body) @loop
(while_statement
  body: (_) @body) @loop
(do_statement
  body: (_) @body
  condition: (_) @condition) @loop

(try_statement
  body: (_) @body) @try
(catch_clause
  body: (_) @body) @else
(finally_clause
  body: (_) @body) @else

(statement_block
  (statement_block) @body @block)

(class_declaration) @definition

(expression_statement) @statement
(call_expression
  function: [
    (parenthesized_expression
      [
        (arrow_function
          body: (_) @body)
        (function_expression
          body: (_) @body)
      ])
    (function_expression
      body: (_) @body)
  ]) @now
