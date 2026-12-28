; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(interpreted_string_literal) @text
(raw_string_literal) @text
(rune_literal) @text

(function_declaration
  name: (_) @name
  body: (_) @body) @function
(method_declaration
  name: (_) @name
  body: (_) @body) @function
(func_literal
  body: (_) @body) @function

(call_expression
  function: (_) @called) @call

; Ways out

(return_statement) @exit
(break_statement) @exit
(continue_statement) @exit
(goto_statement) @exit
(fallthrough_statement) @exit

; Values

(short_var_declaration) @new
(var_declaration
  (var_spec
    value: (_))) @new
(var_spec_list
  (var_spec
    value: (_)) @new)
(var_spec
  type: (_) @type
  value: (_))
(const_declaration
  (const_spec)) @new
(assignment_statement) @set
(inc_statement) @set
(dec_statement) @set
(send_statement) @set
; it waits
(expression_statement
  (unary_expression
    operator: "<-")) @result

; Branches

(if_statement
  consequence: (_) @body) @if
(if_statement
  alternative: (_) @body @else)
(expression_switch_statement) @cases
(type_switch_statement) @cases
(select_statement) @cases.whole
(expression_case
  value: (_) @pattern) @case
(type_case
  type: (_) @pattern) @case
(communication_case
  communication: (_) @pattern) @case
(default_case) @case
(binary_expression
  operator: ["&&" "||"]
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop

(statement_list
  (block) @body @block)

(go_statement
  (call_expression
    function: (func_literal
      body: (_) @body))) @beside
(go_statement
  (call_expression
    function: [
      (identifier)
      (selector_expression)
      (call_expression)
      (index_expression)
      (parenthesized_expression)
    ]) @body) @beside
(defer_statement
  (call_expression
    function: (func_literal
      body: (_) @body))) @at-end
(defer_statement
  (call_expression
    function: [
      (identifier)
      (selector_expression)
      (call_expression)
      (index_expression)
      (parenthesized_expression)
    ]) @body) @at-end

(type_declaration) @definition

(expression_statement) @statement
(call_expression
  function: (func_literal
    body: (_) @body)) @now
