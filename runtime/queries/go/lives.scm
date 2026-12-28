; What is done with types and values: see docs/reference/queries/lives.md.

(import_declaration) @import
(package_clause) @import
(package_clause (package_identifier) @module)
(comment) @comment

; Types

(field_declaration
  name: (_) @name
  type: (_) @type) @field
; embedded: it has the name of its type
(field_declaration
  !name
  type: (_) @type) @field

(var_spec
  name: (_) @name
  type: (_) @type) @variable
(var_spec
  name: (_) @name
  !type
  value: (_) @value) @variable
; without a type of its own, what it is made with says what it keeps: `make(map[string]*T)`
(var_spec
  name: (_) @name
  !type
  value: (expression_list
    (call_expression
      function: (identifier) @_make
      arguments: (argument_list
        .
        (_) @type))) @value
  (#eq? @_make "make")) @variable
(var_spec
  name: (_) @name
  !type
  value: (expression_list
    (composite_literal
      type: [
        (map_type)
        (slice_type)
        (array_type)
      ] @type)) @value) @variable
(const_spec
  name: (_) @name
  value: (_)? @value) @variable

; it names what it takes, and keeps nothing
(function_type) @signature

(composite_literal
  type: [
    (type_identifier)
    (qualified_type)
    (generic_type)
  ] @type) @make
; a list or a map of them, with some written in it: `[]Type{{…}}`
(composite_literal
  type: [
    (slice_type)
    (array_type)
    (implicit_length_array_type)
    (map_type)
  ] @type
  body: (literal_value
    [
      (literal_element (literal_value))
      (keyed_element (_) (literal_element (literal_value)))
    ])) @make
(call_expression
  function: (identifier) @_new
  arguments: (argument_list
    .
    (_) @type)
  (#eq? @_new "new")) @make
; its zero value: `var one Type`
(statement_list
  (var_declaration
    (var_spec
      type: [
        (type_identifier)
        (qualified_type)
        (generic_type)
      ] @type
      !value) @make))

(method_declaration
  receiver: (parameter_list
    (parameter_declaration
      type: (_) @type))) @own
(method_declaration
  receiver: (parameter_list
    (parameter_declaration
      name: (_) @name))) @self
(interface_type
  (type_elem) @type) @kind

; (what a function gives back may stand in brackets, as parameters do)
(function_declaration
  parameters: (parameter_list
    (parameter_declaration
      type: (_) @type) @parameter))
(method_declaration
  parameters: (parameter_list
    (parameter_declaration
      type: (_) @type) @parameter))
(func_literal
  parameters: (parameter_list
    (parameter_declaration
      type: (_) @type) @parameter))
(method_elem
  parameters: (parameter_list
    (parameter_declaration
      type: (_) @type) @parameter))
(function_declaration
  parameters: (parameter_list
    (variadic_parameter_declaration
      type: (_) @type) @parameter))
(method_declaration
  parameters: (parameter_list
    (variadic_parameter_declaration
      type: (_) @type) @parameter))
(function_declaration
  result: (_) @type) @result
(method_declaration
  result: (_) @type) @result

; Values

(keyed_element
  .
  (literal_element) @name
  (literal_element) @value) @entry

(assignment_statement
  left: (_) @to
  operator: "="
  right: (_) @value) @assign
((assignment_statement
  left: (_) @to
  operator: _ @_operator
  right: (_) @value) @update
  (#not-eq? @_operator "="))
(inc_statement (_) @to) @update
(dec_statement (_) @to) @update
(short_var_declaration
  left: (_) @to
  right: (_) @value) @let
(var_spec
  name: (_) @to
  value: (_) @value) @let
(range_clause
  left: (_) @to
  right: (_) @value) @let

(unary_expression
  operator: "&"
  operand: (_) @value) @lend
(index_expression
  index: (_) @index)

(call_expression
  function: (identifier) @_does
  arguments: (argument_list
    .
    (_) @to)
  (#any-of? @_does "delete" "clear" "close" "copy")) @update
(send_statement
  channel: (_) @to
  value: (_) @value) @update
; `sync.Map`, `sync/atomic`, `list.List`
(call_expression
  function: (selector_expression
    operand: (_) @to
    field: (field_identifier) @_does)
  (#any-of? @_does
    "Store" "Delete" "LoadOrStore" "LoadAndDelete" "Swap" "CompareAndSwap" "CompareAndDelete"
    "PushBack" "PushFront" "Remove")) @update

(call_expression
  function: (_) @function
  arguments: (_) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  (call_expression) @statement)
(go_statement
  (call_expression) @statement)
(defer_statement
  (call_expression) @statement)

(if_statement
  condition: (_) @condition)
(for_statement
  (for_clause
    condition: (_) @condition))
(for_statement
  .
  (_) @condition
  .
  (block)
  (#not-match? @condition "^(range|[^;]*:=)"))
(expression_switch_statement
  value: (_) @condition)
(expression_case
  value: (_) @condition)

(return_statement (_) @return)
(func_literal
  body: (_) @closure)

; `db:"outside"` behind a field
(field_declaration
  tag: (raw_string_literal) @value) @outside

; it only looks at what it is called on, or waits for it, or writes a line of a log
((call_expression
  function: (selector_expression
    field: (field_identifier) @_does)) @looks
  (#match? @_does "^(R?(Un)?[Ll]ock|Wait|Load|Len|String|Error|(Log|Trace|Debug|Info|Warn|Warning|Error|Print)(f|w|ln)?(Context)?)$"))
((call_expression
  function: (identifier) @_does) @looks
  (#any-of? @_does "len" "cap" "min" "max"))

(interpreted_string_literal) @text
(raw_string_literal) @text
