; What a function does, step by step: see docs/reference/queries/steps.md.

; What a constructor gives to its members is a part of what it does. (Before the patterns of C: of
; two marks of one function the first holds.)
(function_definition
  declarator: (function_declarator
    declarator: [
      (identifier) @name
      (field_identifier) @name
      (qualified_identifier
        name: (identifier) @name)
      (qualified_identifier
        name: (qualified_identifier
          name: (identifier) @name))
    ])
  (field_initializer_list) @body
  body: (_) @body) @function

; inherits: c

(raw_string_literal) @text

; `Name::method`, `~Name`, `operator==`, `T& at()`
(function_definition
  declarator: [
    (function_declarator
      declarator: [(field_identifier) (destructor_name) (operator_name)] @name)
    (function_declarator
      declarator: (template_function
        name: (_) @name))
    (function_declarator
      declarator: (qualified_identifier
        name: [(identifier) (destructor_name) (operator_name)] @name))
    (function_declarator
      declarator: (qualified_identifier
        name: (qualified_identifier
          name: [(identifier) (destructor_name) (operator_name)] @name)))
    (function_declarator
      declarator: (qualified_identifier
        name: (qualified_identifier
          name: (qualified_identifier
            name: [(identifier) (destructor_name) (operator_name)] @name))))
    (reference_declarator
      (function_declarator
        declarator: [(identifier) (field_identifier) (operator_name)] @name))
    (reference_declarator
      (function_declarator
        declarator: (qualified_identifier
          name: [(identifier) (operator_name)] @name)))
    (pointer_declarator
      declarator: (function_declarator
        declarator: (field_identifier) @name))
    (pointer_declarator
      declarator: (function_declarator
        declarator: (qualified_identifier
          name: (identifier) @name)))
    (operator_cast
      type: (_) @name)
    (qualified_identifier
      name: (operator_cast
        type: (_) @name))
  ]
  body: (_) @body) @function
(field_initializer) @set
(field_initializer
  (template_method) @called) @call

(lambda_expression
  body: (_) @body) @function
; a lambda with the name that it is given
(init_declarator
  declarator: (identifier) @name
  value: (lambda_expression
    body: (_) @body) @function)
(assignment_expression
  left: (_) @name
  right: (lambda_expression
    body: (_) @body) @function)
(call_expression
  function: [
    (lambda_expression
      body: (_) @body)
    (parenthesized_expression
      (lambda_expression
        body: (_) @body))
  ]) @now

(new_expression
  type: (_) @called) @call

; `std::lock_guard<std::mutex> lock(mutex_);` reads to the grammar as a function that is declared
(compound_statement
  (declaration
    declarator: (function_declarator
      declarator: (identifier)
      parameters: (parameter_list
        .
        (parameter_declaration
          type: [(type_identifier) (qualified_identifier)]
          !declarator)
        .))) @new)

; Ways out

(throw_statement) @exit
(co_return_statement) @exit
((attributed_statement
  (attribute_declaration
    (attribute
      name: (identifier) @_word))) @exit
  (#eq? @_word "fallthrough"))

; Values

(delete_expression) @set
; it gives one to whoever asks, and goes on when that one wants more
(co_yield_statement) @set

(binary_expression
  operator: ["and" "or"]
  right: (_) @maybe)

(for_range_loop
  body: (_) @body) @loop

(try_statement
  body: (_) @body) @try
(catch_clause
  body: (_) @body) @else

(conditional_expression
  consequence: [(qualified_identifier) (this)] @result)
(conditional_expression
  alternative: [(qualified_identifier) (this)] @result)

[
  (class_specifier
    body: (_))
  (alias_declaration)
  (template_declaration)
] @definition
