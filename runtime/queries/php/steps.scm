; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(string) @text
(encapsed_string) @text
(heredoc) @text
(nowdoc) @text

(function_definition
  name: (_) @name
  body: (_) @body) @function
(method_declaration
  name: (_) @name
  body: (_) @body) @function
(anonymous_function
  body: (_) @body) @function
(arrow_function
  body: (_) @body) @function
; a function with the name that it is given
(assignment_expression
  left: (_) @name
  right: [
    (anonymous_function
      body: (_) @body)
    (arrow_function
      body: (_) @body)
  ] @function)

(function_call_expression
  function: (_) @called) @call
(function_call_expression
  function: (parenthesized_expression
    [
      (anonymous_function
        body: (_) @body)
      (arrow_function
        body: (_) @body)
    ])) @now
(member_call_expression
  object: (_) @called
  name: (_) @called) @call
(nullsafe_member_call_expression
  object: (_) @called
  name: (_) @called) @call
(scoped_call_expression
  scope: (_) @called
  name: (_) @called) @call
(object_creation_expression
  [(name) (qualified_name) (variable_name)] @called) @call
(object_creation_expression
  (anonymous_class)) @call
; what is no function but reads and works like a call
(echo_statement) @call
(print_intrinsic) @call
(include_expression) @call
(include_once_expression) @call
(require_expression) @call
(require_once_expression) @call

; Ways out

(return_statement) @exit
(break_statement) @exit
(continue_statement) @exit
(throw_expression) @exit
(goto_statement) @exit
(exit_statement) @exit
((expression_statement
  (name) @exit)
  (#match? @exit "^(die|exit)$"))

; Values

(assignment_expression) @set
(reference_assignment_expression) @set
(augmented_assignment_expression) @set
(update_expression) @set
(unset_statement) @set
(static_variable_declaration
  value: (_)) @new
; it gives one to whoever asks, and goes on when that one wants more
(yield_expression) @set

(arrow_function
  body: [
    (array_creation_expression) (binary_expression) (boolean) (class_constant_access_expression)
    (integer) (member_access_expression) (null) (string) (subscript_expression)
    (unary_op_expression) (variable_name)
  ] @result)

; Branches

(if_statement
  body: (_) @body) @if
(else_if_clause
  body: (_) @body) @else
(else_clause
  body: (_) @body) @else

(conditional_expression
  condition: (_) @condition
  body: (_) @body) @if
(conditional_expression
  body: (_)
  alternative: (_) @else)
; `$found ?: $fallback`
(conditional_expression
  !body
  alternative: (_) @maybe)
(conditional_expression
  body: [
    (array_creation_expression) (binary_expression) (boolean) (class_constant_access_expression)
    (integer) (member_access_expression) (null) (string) (subscript_expression)
    (unary_op_expression) (variable_name)
  ] @result)
(conditional_expression
  alternative: [
    (array_creation_expression) (binary_expression) (boolean) (class_constant_access_expression)
    (integer) (member_access_expression) (null) (string) (subscript_expression)
    (unary_op_expression) (variable_name)
  ] @result)

(binary_expression
  operator: ["&&" "||" "??" "and" "or"]
  right: (_) @maybe)
(augmented_assignment_expression
  operator: "??="
  right: (_) @maybe)

(switch_statement) @cases
(switch_statement
  body: (switch_block
    (default_statement))) @cases.whole
(case_statement
  value: (_) @pattern) @case.falls
(default_statement) @case.falls

; (without a default, a value that no arm names raises)
(match_expression) @cases.whole
(match_conditional_expression
  conditional_expressions: (_) @pattern
  return_expression: (_) @body) @case
(match_default_expression
  "default" @pattern
  return_expression: (_) @body) @case
(match_conditional_expression
  return_expression: [
    (array_creation_expression) (binary_expression) (boolean) (class_constant_access_expression)
    (integer) (member_access_expression) (null) (string) (subscript_expression) (variable_name)
  ] @result)
(match_default_expression
  return_expression: [
    (array_creation_expression) (binary_expression) (boolean) (class_constant_access_expression)
    (integer) (member_access_expression) (null) (string) (subscript_expression) (variable_name)
  ] @result)

(for_statement
  body: (_) @body) @loop
(foreach_statement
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

(compound_statement
  (compound_statement) @body @block)

; what is defined in a function does nothing there
(anonymous_class) @definition

(expression_statement) @statement
