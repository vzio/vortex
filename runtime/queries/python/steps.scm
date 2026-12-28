; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(string) @text

(function_definition
  name: (_) @name
  body: (_) @body) @function
(lambda
  body: (_) @body) @function

; a function with the name that it is given
(assignment
  left: (_) @name
  right: (lambda
    body: (_) @body) @function)
(keyword_argument
  name: (_) @name
  value: (lambda
    body: (_) @body) @function)
(pair
  key: (_) @name
  value: (lambda
    body: (_) @body) @function)

(lambda
  body: [
    (attribute) (await) (binary_operator) (boolean_operator) (call) (comparison_operator)
    (dictionary) (false) (float) (identifier) (integer) (list) (none) (not_operator)
    (parenthesized_expression) (string) (subscript) (true) (tuple) (unary_operator)
  ] @result)

(call
  function: (_) @called) @call

; Ways out

(return_statement) @exit
(raise_statement) @exit
(break_statement) @exit
(continue_statement) @exit

; Values
; A name by itself is the function's own; a part of something was there already.

(assignment
  left: (identifier)
  right: (_)) @new
(assignment
  left: [
    (pattern_list)
    (tuple_pattern)
    (list_pattern)
  ] @_left
  right: (_)
  (#not-match? @_left "[.\\[][A-Za-z_0-9]")) @new
(assignment
  left: [
    (attribute)
    (subscript)
  ]
  right: (_)) @set
(assignment
  left: [
    (pattern_list)
    (tuple_pattern)
    (list_pattern)
  ] @_left
  right: (_)
  (#match? @_left "[.\\[][A-Za-z_0-9]")) @set
(assignment
  type: (_) @type
  right: (_))
(named_expression) @new
(augmented_assignment) @set
(delete_statement) @set
; it gives one to whoever asks, and goes on when that one wants more
(yield) @set

; Branches

(if_statement
  consequence: (_) @body) @if
(elif_clause
  consequence: (_) @body) @else
(else_clause
  body: (_) @body) @else

; `a if c else b`: the condition stands after what it decides
(conditional_expression
  .
  (_) @body
  "if"
  .
  (_) @condition) @if
(conditional_expression
  "else"
  .
  (_) @body @else)

(match_statement) @cases
; a lone name, or `_`, takes all that is left
(match_statement
  body: (block
    (case_clause
      .
      (case_pattern) @_any
      .
      consequence: (_))
    (#match? @_any "^[a-z_][A-Za-z0-9_]*$"))) @cases.whole
(case_clause
  (case_pattern) @pattern
  guard: (_)? @pattern
  consequence: (_) @body) @case

(boolean_operator
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop
(while_statement
  body: (_) @body) @loop
; a comprehension runs its first part once for each round that the rest of it says
(list_comprehension
  body: (_) @body
  (for_in_clause) @condition
  [(for_in_clause) (if_clause)]* @condition
  .) @loop
(set_comprehension
  body: (_) @body
  (for_in_clause) @condition
  [(for_in_clause) (if_clause)]* @condition
  .) @loop
(dictionary_comprehension
  body: (_) @body
  (for_in_clause) @condition
  [(for_in_clause) (if_clause)]* @condition
  .) @loop
(generator_expression
  body: (_) @body
  (for_in_clause) @condition
  [(for_in_clause) (if_clause)]* @condition
  .) @loop

(try_statement
  body: (_) @body) @try
(except_clause
  (block) @body) @else
(finally_clause
  (block) @body) @else

(with_statement
  body: (_) @body) @block

(class_definition) @definition

(expression_statement) @statement
; its row says that it is a check, not only what is called in it
(assert_statement) @statement
(call
  function: (parenthesized_expression
    (lambda
      body: (_) @body))) @now
