; What is done with types and values: see docs/reference/queries/lives.md.

(preproc_include) @import
(comment) @comment

; Types

; (one with a default value, which C++ has, says that itself)
((field_declaration
  type: (_) @type
  declarator: [
    (field_identifier) @name
    (pointer_declarator declarator: (field_identifier) @name)
    (pointer_declarator declarator: (pointer_declarator declarator: (field_identifier) @name))
    (array_declarator declarator: (field_identifier) @name)
    (pointer_declarator declarator: (array_declarator declarator: (field_identifier) @name))
    (function_declarator
      declarator: (parenthesized_declarator
        (pointer_declarator declarator: (field_identifier) @name)))
    (pointer_declarator
      declarator: (function_declarator
        declarator: (parenthesized_declarator
          (pointer_declarator declarator: (field_identifier) @name))))
  ]) @field
  (#not-match? @field "(=|\\{)[^;{}]*\\}?;$"))
(enumerator
  name: (_) @name) @field

; outside of every function, it lives as long as the program
(declaration
  type: (_) @type
  declarator: [
    (identifier) @name
    (pointer_declarator declarator: (identifier) @name)
    (pointer_declarator declarator: (pointer_declarator declarator: (identifier) @name))
    (array_declarator declarator: (identifier) @name)
    (pointer_declarator declarator: (array_declarator declarator: (identifier) @name))
  ]) @variable
(declaration
  type: (_) @type
  declarator: (init_declarator
    declarator: [
      (identifier) @name
      (pointer_declarator declarator: (identifier) @name)
      (pointer_declarator declarator: (pointer_declarator declarator: (identifier) @name))
      (array_declarator declarator: (identifier) @name)
      (pointer_declarator declarator: (array_declarator declarator: (identifier) @name))
    ]
    value: (_) @value)) @variable
(preproc_def
  name: (_) @name
  value: (_)? @value) @variable

; a pointer to a function names what it takes, and keeps nothing
(field_declaration
  declarator: [
    (function_declarator declarator: (parenthesized_declarator))
    (pointer_declarator declarator: (function_declarator declarator: (parenthesized_declarator)))
  ]) @signature
(type_definition
  declarator: (function_declarator declarator: (parenthesized_declarator))) @signature
(parameter_declaration
  declarator: (function_declarator)) @signature

; `struct a x = {…}`, but not an array of pointers
(declaration
  type: (_) @type
  declarator: (init_declarator
    declarator: [(identifier) (array_declarator declarator: (identifier))]
    value: (initializer_list))) @make
(compound_literal_expression
  type: (type_descriptor
    type: (_) @type
    !declarator)) @make
; a local `struct a x;` is one, too
((compound_statement
  (declaration
    type: (struct_specifier !body) @type
    declarator: [(identifier) (array_declarator declarator: (identifier))]) @make)
  (#not-match? @make "^extern"))
; `malloc(sizeof(struct a))`, also times a count; a typedef's name reads as a value there
((call_expression
  function: (identifier) @_alloc
  arguments: (argument_list
    [
      (sizeof_expression
        [
          type: (type_descriptor type: (_) @type !declarator)
          value: (parenthesized_expression (identifier) @type)
        ])
      (binary_expression
        (sizeof_expression
          [
            type: (type_descriptor type: (_) @type !declarator)
            value: (parenthesized_expression (identifier) @type)
          ]))
    ])) @make
  (#any-of? @_alloc "malloc" "calloc" "aligned_alloc"))

(parameter_declaration
  type: (_) @type
  declarator: [
    (identifier) @name
    (pointer_declarator declarator: (identifier) @name)
    (pointer_declarator declarator: (pointer_declarator declarator: (identifier) @name))
    (array_declarator declarator: (identifier) @name)
  ]) @parameter
(parameter_declaration
  type: (_) @type) @parameter

(function_definition
  type: (_) @type
  declarator: [(function_declarator) (pointer_declarator)]) @result
(declaration
  type: (_) @type
  declarator: [
    (function_declarator declarator: (identifier))
    (pointer_declarator declarator: (function_declarator declarator: (identifier)))
  ]) @result

; the tags query marks only the name of a struct: its body says here whose the fields are
(struct_specifier
  name: (type_identifier) @type
  body: (field_declaration_list)) @own
(union_specifier
  name: (type_identifier) @type
  body: (field_declaration_list)) @own
(type_definition
  type: (struct_specifier !name body: (field_declaration_list))
  declarator: (type_identifier) @type) @own

; Values

; `.name = value`
(initializer_list
  (initializer_pair
    .
    designator: (field_designator (field_identifier) @name)
    .
    value: (_) @value) @entry)

(assignment_expression
  left: [(identifier) (field_expression) (subscript_expression)] @to
  operator: "="
  right: (_) @value) @assign
; what is pointed at gets it, not the pointer
(assignment_expression
  left: [(pointer_expression) (parenthesized_expression)] @to
  operator: "="
  right: (_) @value) @update
((assignment_expression
  left: (_) @to
  operator: _ @_operator
  right: (_) @value) @update
  (#not-eq? @_operator "="))
(update_expression
  argument: (_) @to) @update
(init_declarator
  declarator: [
    (identifier) @to
    (pointer_declarator declarator: (identifier) @to)
    (pointer_declarator declarator: (pointer_declarator declarator: (identifier) @to))
    (array_declarator declarator: (identifier) @to)
    (pointer_declarator declarator: (array_declarator declarator: (identifier) @to))
  ]
  value: (_) @value) @let

(pointer_expression
  operator: "&"
  argument: (_) @value) @lend
; (`a[i++]` changes `i`: a mark on the same text would say it is only read)
((subscript_expression
  (_)
  .
  (_) @index)
  (#not-match? @index "\\+\\+|--"))

; the functions of the standard library that write into their first argument
((call_expression
  function: (identifier) @_does
  arguments: (argument_list
    .
    (_) @to)) @update
  (#any-of? @_does
    "memcpy" "memmove" "memset" "strcpy" "strncpy" "strcat" "strncat" "sprintf" "snprintf"
    "atomic_init" "atomic_store" "atomic_store_explicit" "atomic_exchange"
    "atomic_exchange_explicit" "atomic_fetch_add" "atomic_fetch_add_explicit" "atomic_fetch_sub"
    "atomic_fetch_sub_explicit" "atomic_fetch_or" "atomic_fetch_and"))

(call_expression
  function: (_) @function
  arguments: (_) @arguments) @call

(expression_statement
  (call_expression) @statement)

(if_statement
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(do_statement
  condition: (_) @condition)
(for_statement
  condition: (_) @condition)
(switch_statement
  condition: (_) @condition)
(case_statement
  value: (_) @condition)
(conditional_expression
  condition: (_) @condition)

(return_statement (_) @return)

; a function kept in a field and given the thing itself, `c->on_close(c)`: that reads the field
((call_expression
  function: (field_expression
    argument: (identifier) @_of)
  arguments: (argument_list
    .
    (identifier) @_first)) @looks
  (#eq? @_of @_first))
((call_expression
  function: (field_expression
    argument: (field_expression
      argument: (identifier) @_of))
  arguments: (argument_list
    .
    (identifier) @_first)) @looks
  (#eq? @_of @_first))

(string_literal) @text
