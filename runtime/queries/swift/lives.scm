; What is done with types and values: see docs/reference/queries/lives.md.

(import_declaration) @import
(comment) @comment
(multiline_comment) @comment

; Types

; a stored property: a computed one keeps nothing
(class_body
  (property_declaration
    !computed_value
    name: (pattern bound_identifier: (simple_identifier) @name)
    (type_annotation (_) @type)?
    value: (_)? @value) @field)
(protocol_property_declaration
  name: (pattern bound_identifier: (simple_identifier) @name)
  (type_annotation (_) @type)) @field
(enum_entry
  name: (simple_identifier) @name
  data_contents: (_)? @type) @field

(source_file
  (property_declaration
    !computed_value
    name: (pattern bound_identifier: (simple_identifier) @name)
    (type_annotation (_) @type)?
    value: (_)? @value) @variable)

; it names what it takes, and keeps nothing
(function_type) @signature

; `A(…)`, `A.init(…)`, `A<B>()`, `let a: A = .init()`
((call_expression
  .
  (simple_identifier) @type) @make
  (#match? @type "^[A-Z]"))
((call_expression
  .
  (navigation_expression
    target: (simple_identifier) @type
    suffix: (navigation_suffix suffix: (simple_identifier) @_init))) @make
  (#eq? @_init "init"))
(constructor_expression
  constructed_type: (user_type) @type) @make
((property_declaration
  (type_annotation (_) @type)
  value: (call_expression . (prefix_expression target: (simple_identifier) @_init))) @make
  (#eq? @_init "init"))
((call_expression
  .
  (navigation_expression
    target: (simple_identifier) @type
    suffix: (navigation_suffix suffix: (simple_identifier) @name))) @make.through
  (#match? @type "^[A-Z]"))
((call_expression
  .
  (simple_identifier) @_self) @make.self
  (#eq? @_self "Self"))

(class_declaration
  declaration_kind: "extension"
  name: (user_type) @type) @own

(inheritance_specifier
  inherits_from: (user_type) @type) @kind

(parameter
  name: (simple_identifier) @name
  [
    (user_type) (optional_type) (array_type) (dictionary_type) (tuple_type) (function_type)
    (existential_type) (opaque_type)
  ] @type) @parameter
(function_declaration
  name: [
    (user_type) (optional_type) (array_type) (dictionary_type) (tuple_type) (existential_type)
    (opaque_type)
  ] @type) @result
(protocol_function_declaration
  return_type: (_) @type) @result
((function_declaration
  name: [(user_type) (optional_type)] @_type) @result.self
  (#match? @_type "^Self\\??$"))

(init_declaration) @constructor
(deinit_declaration
  "deinit" @name) @end

; Values

; the labels of what a type is made with are its fields, where it has no `init` of its own
((call_expression
  .
  (simple_identifier) @_type
  (call_suffix
    (value_arguments
      (value_argument
        name: (value_argument_label (simple_identifier) @name)
        value: (_) @value) @entry)))
  (#match? @_type "^[A-Z]"))

(assignment
  target: (directly_assignable_expression) @to
  operator: "="
  result: (_) @value) @assign
((assignment
  target: (directly_assignable_expression) @to
  operator: _ @_operator
  result: (_) @value) @update
  (#not-eq? @_operator "="))

(property_declaration
  name: (pattern) @to
  value: (_) @value) @let
(for_statement
  item: (pattern) @to
  collection: (_) @value) @let
; `if let a = b`, `guard let a = b`, `while let a = b`
(if_statement
  bound_identifier: (simple_identifier) @to
  .
  condition: "="
  .
  condition: (_) @value) @let
(guard_statement
  bound_identifier: (simple_identifier) @to
  .
  condition: "="
  .
  condition: (_) @value) @let
(while_statement
  bound_identifier: (simple_identifier) @to
  .
  condition: "="
  .
  condition: (_) @value) @let

(prefix_expression
  operation: "&"
  target: (_) @value) @lend
(call_suffix
  (value_arguments
    "["
    (value_argument
      value: (_) @index)))

; the collections of the standard library that change
((call_expression
  .
  (navigation_expression
    target: (_) @to
    suffix: (navigation_suffix suffix: (simple_identifier) @_does))) @update
  (#any-of? @_does
    "append" "insert" "remove" "removeAll" "removeFirst" "removeLast" "removeValue"
    "removeSubrange" "popLast" "popFirst" "updateValue" "merge" "sort" "shuffle" "reverse"
    "swapAt" "formUnion" "formIntersection" "formSymmetricDifference" "subtract" "toggle"))

(call_expression
  .
  (_) @function
  (call_suffix
    (value_arguments "(") @arguments)) @call
(call_expression
  .
  (_) @function
  (call_suffix
    .
    (lambda_literal) @arguments)) @call

; made for what it does, for nobody takes what it gives back
(statements
  [
    (call_expression) @statement
    (await_expression expr: (call_expression) @statement)
    (try_expression expr: (call_expression) @statement)
    (try_expression expr: (await_expression expr: (call_expression) @statement))
  ])

(if_statement
  condition: (_) @condition)
(guard_statement
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(repeat_while_statement
  condition: (_) @condition)
(switch_statement
  expr: (_) @condition)
(ternary_expression
  condition: (_) @condition)
(where_clause
  (_) @condition)

(control_transfer_statement
  "return"
  result: (_) @return)
(lambda_literal
  (statements) @closure)

; `@Key("outside") var name`
(property_declaration
  (modifiers
    (attribute
      (line_string_literal) @value) @outside))

; it only looks at what it is called on, or waits for it, or writes a line of a log
((call_expression
  .
  (navigation_expression
    suffix: (navigation_suffix suffix: (simple_identifier) @_does))) @looks
  (#any-of? @_does
    "contains" "first" "last" "firstIndex" "map" "compactMap" "flatMap" "filter" "reduce"
    "forEach" "joined" "sorted" "reversed" "enumerated" "min" "max" "prefix" "suffix"
    "hasPrefix" "hasSuffix" "lowercased" "uppercased" "split" "starts" "allSatisfy" "lock"
    "unlock" "log" "debug" "info" "notice" "warning" "error"))

(line_string_literal) @text
(multi_line_string_literal) @text
(raw_string_literal) @text
