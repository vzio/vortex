; What a function does, step by step: see docs/reference/queries/steps.md.

(comment) @comment
(string_literal) @text
(concatenated_string) @text
(char_literal) @text

(function_definition
  declarator: [
    (function_declarator
      declarator: (identifier) @name)
    (pointer_declarator
      declarator: (function_declarator
        declarator: (identifier) @name))
    (pointer_declarator
      declarator: (pointer_declarator
        declarator: (function_declarator
          declarator: (identifier) @name)))
  ]
  body: (_) @body) @function

; `SYSCALL_DEFINE2(name, ...) { }`: a macro writes the head of the function
((expression_statement
  (call_expression
    function: (identifier) @_macro
    arguments: (argument_list
      .
      (identifier) @name)))
  .
  (compound_statement) @body @function
  (#match? @_macro "DEFINE[0-9x]*$"))

(call_expression
  function: (_) @called) @call
(gnu_asm_expression
  assembly_code: (_) @called) @call

; Ways out

(return_statement) @exit
(break_statement) @exit
(continue_statement) @exit
(goto_statement) @exit
; `fallthrough;` of the kernel and of others, a macro
((expression_statement
  (identifier) @_word) @exit
  (#eq? @_word "fallthrough"))

; Values

(declaration
  declarator: (init_declarator)) @new
(assignment_expression) @set
(update_expression) @set

; Branches

(if_statement
  consequence: (_) @body) @if
(else_clause
  (_) @body) @else
(conditional_expression
  condition: (_) @condition
  consequence: (_) @body) @if
(conditional_expression
  consequence: (_)
  alternative: (_) @else)
; `found ?: fallback`
(conditional_expression
  !consequence
  alternative: (_) @maybe)
(conditional_expression
  consequence: [
    (binary_expression) (char_literal) (false) (field_expression) (identifier) (null)
    (number_literal) (pointer_expression) (string_literal) (subscript_expression) (true)
    (unary_expression)
  ] @result)
(conditional_expression
  alternative: [
    (binary_expression) (char_literal) (false) (field_expression) (identifier) (null)
    (number_literal) (pointer_expression) (string_literal) (subscript_expression) (true)
    (unary_expression)
  ] @result)
(switch_statement) @cases
(switch_statement
  body: (compound_statement
    (case_statement
      !value))) @cases.whole
(case_statement
  value: (_) @pattern) @case.falls
(case_statement
  !value) @case.falls
(binary_expression
  operator: ["&&" "||"]
  right: (_) @maybe)

(for_statement
  body: (_) @body) @loop
(while_statement
  body: (_) @body) @loop
(do_statement
  body: (_) @body
  condition: (_) @condition) @loop

(compound_statement
  (compound_statement) @body @block)
; where a `goto` arrives
(labeled_statement
  (statement) @body) @block

; `__try` of Microsoft's compiler
(seh_try_statement
  body: (_) @body) @try
(seh_except_clause
  body: (_) @body) @else
(seh_finally_clause
  body: (_) @body) @else

; What is there only in some builds. The body of a branch is from its first statement to its last:
; both are anchored, so that a long branch is matched once.

(preproc_ifdef
  !alternative
  name: (_)
  .
  (_) @body
  .) @compiled
(preproc_ifdef
  !alternative
  name: (_)
  .
  (_) @body
  (_) @body
  .) @compiled
(preproc_ifdef
  name: (_)
  .
  (_) @body
  . alternative: (_)) @compiled
(preproc_ifdef
  name: (_)
  .
  (_) @body
  (_) @body
  . alternative: (_)) @compiled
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
(preproc_if
  condition: (_)
  .
  (_) @body
  . alternative: (_)) @compiled
(preproc_if
  condition: (_)
  .
  (_) @body
  (_) @body
  . alternative: (_)) @compiled
; `#elif` is told as `else if` is
(preproc_elif) @body @else
(preproc_elif
  !alternative
  condition: (_)
  .
  (_) @body
  .) @compiled
(preproc_elif
  !alternative
  condition: (_)
  .
  (_) @body
  (_) @body
  .) @compiled
(preproc_elif
  condition: (_)
  .
  (_) @body
  . alternative: (_)) @compiled
(preproc_elif
  condition: (_)
  .
  (_) @body
  (_) @body
  . alternative: (_)) @compiled
(preproc_elifdef) @body @else
(preproc_elifdef
  !alternative
  name: (_)
  .
  (_) @body
  .) @compiled
(preproc_elifdef
  !alternative
  name: (_)
  .
  (_) @body
  (_) @body
  .) @compiled
(preproc_elifdef
  name: (_)
  .
  (_) @body
  . alternative: (_)) @compiled
(preproc_elifdef
  name: (_)
  .
  (_) @body
  (_) @body
  . alternative: (_)) @compiled
(preproc_else
  .
  (_) @body
  .) @else
(preproc_else
  .
  (_) @body
  (_) @body
  .) @else

; what is defined in a function does nothing there
[
  (type_definition)
  (struct_specifier
    body: (_))
  (union_specifier
    body: (_))
  (enum_specifier
    body: (_))
  (preproc_def)
  (preproc_function_def)
] @definition

(expression_statement) @statement
