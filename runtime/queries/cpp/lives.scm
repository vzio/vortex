; What is done with types and values: see docs/reference/queries/lives.md.

(using_declaration) @import

; Types

(field_declaration
  type: (_) @type
  declarator: (reference_declarator (field_identifier) @name)) @field
; `int limit = 8;` and `int limit{8};` in a class
(field_declaration
  type: (_) @type
  declarator: [
    (field_identifier) @name
    (pointer_declarator declarator: (field_identifier) @name)
    (array_declarator declarator: (field_identifier) @name)
  ]
  default_value: (_) @value) @field

; inherits: c
(declaration
  type: (_) @type
  declarator: (reference_declarator (identifier) @name)) @variable

; `new A`, `A(…)`, `A{…}`, `A x(…)`, `A x;`
(new_expression
  type: (_) @type) @make
(call_expression
  function: [(identifier) (template_function) (qualified_identifier)] @type) @make
(call_expression
  function: (qualified_identifier
    scope: (_) @type
    name: (identifier) @name)) @make.through
((call_expression
  function: [
    (template_function
      name: (identifier) @_maker
      arguments: (template_argument_list . (type_descriptor type: (_) @type !declarator)))
    (qualified_identifier
      name: (template_function
        name: (identifier) @_maker
        arguments: (template_argument_list . (type_descriptor type: (_) @type !declarator))))
  ]) @make
  (#any-of? @_maker "make_unique" "make_shared"))
(compound_literal_expression
  type: [(type_identifier) (template_type) (qualified_identifier)] @type) @make
(declaration
  type: (_) @type
  declarator: (init_declarator
    declarator: (identifier)
    value: (argument_list))) @make
(compound_statement
  (declaration
    type: [(type_identifier) (template_type) (qualified_identifier)] @type
    declarator: (identifier)) @make)

(class_specifier
  name: (type_identifier) @type
  body: (field_declaration_list)) @own
; the names of a constructor and a destructor are the class's own
(function_definition
  !type
  declarator: (function_declarator declarator: (identifier) @type @own))
(destructor_name (identifier) @type @own)
((qualified_identifier
  scope: (namespace_identifier) @_scope
  name: (identifier) @type @own)
  (#eq? @_scope @type))

; `void A::f()` stands outside of the class
(function_definition
  declarator: [
    (function_declarator
      declarator: (qualified_identifier scope: (_) @type))
    (pointer_declarator
      declarator: (function_declarator
        declarator: (qualified_identifier scope: (_) @type)))
    (reference_declarator
      (function_declarator
        declarator: (qualified_identifier scope: (_) @type)))
  ]) @own
(function_definition
  declarator: (function_declarator
    declarator: (qualified_identifier
      name: (qualified_identifier scope: (_) @type)))) @own

(base_class_clause
  [(type_identifier) (qualified_identifier) (template_type)] @type) @kind

(parameter_declaration
  type: (_) @type
  declarator: (reference_declarator (identifier) @name)) @parameter
(optional_parameter_declaration
  type: (_) @type
  declarator: [
    (identifier) @name
    (pointer_declarator declarator: (identifier) @name)
    (reference_declarator (identifier) @name)
  ]) @parameter

(function_definition
  type: (_) @type
  declarator: (reference_declarator)) @result
(function_definition
  declarator: (function_declarator
    (trailing_return_type (type_descriptor) @type))) @result
(field_declaration
  type: (_) @type
  declarator: [
    (function_declarator declarator: (field_identifier))
    (pointer_declarator declarator: (function_declarator declarator: (field_identifier)))
    (reference_declarator (function_declarator declarator: (field_identifier)))
  ]) @result

; a function without a type, named as its class is: it fills a new one
((function_definition
  !type
  declarator: (function_declarator
    declarator: [(identifier) (qualified_identifier name: (identifier))] @_name)) @constructor
  (#not-match? @_name "^TEST"))
(function_definition
  declarator: (function_declarator
    declarator: [
      (destructor_name) @name
      (qualified_identifier name: (destructor_name)) @name
    ])) @end

; Values

; `: limit_(limit)`
(field_initializer
  (field_identifier) @name
  [
    (argument_list . (_) @value .)
    (initializer_list . (_) @value .)
  ]) @entry
(field_initializer
  (field_identifier) @name) @entry

(init_declarator
  declarator: [
    (reference_declarator (identifier) @to)
    (reference_declarator (structured_binding_declarator) @to)
    (structured_binding_declarator) @to
  ]
  value: (_) @value) @let
(for_range_loop
  declarator: (_) @to
  right: (_) @value) @let

; the collections and the holders of the standard library that change
(call_expression
  function: (field_expression
    argument: (_) @to
    field: (field_identifier) @_does)
  (#any-of? @_does
    "push_back" "push_front" "emplace" "emplace_back" "emplace_front" "try_emplace"
    "insert_or_assign" "push" "pop" "pop_back" "pop_front" "insert" "erase" "extract" "merge"
    "splice" "clear" "resize" "assign" "append" "replace" "swap" "reset" "release" "remove"
    "remove_if" "unique" "reverse" "sort" "set" "store" "exchange" "fetch_add" "fetch_sub"
    "fetch_or" "fetch_and" "fetch_xor" "compare_exchange_weak" "compare_exchange_strong")) @update

(co_return_statement (_) @return)
(lambda_expression
  body: (_) @closure)

; it only looks at what it is called on, or waits for it
((call_expression
  function: (field_expression
    field: (field_identifier) @_does)) @looks
  (#any-of? @_does
    "size" "length" "empty" "capacity" "count" "contains" "find" "at" "begin" "end" "cbegin"
    "cend" "rbegin" "rend" "front" "back" "top" "data" "c_str" "substr" "compare" "starts_with"
    "ends_with" "get" "value" "value_or" "has_value" "load" "lock" "unlock" "try_lock" "wait"
    "joinable" "what"))

(raw_string_literal) @text
