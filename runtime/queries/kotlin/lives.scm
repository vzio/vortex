; What is done with types and values: see docs/reference/queries/lives.md.

(import_header) @import
(package_header) @import
(package_header (identifier) @module)
(line_comment) @comment
(multiline_comment) @comment
; only the letters: what a `$` puts in is code
(string_content) @text

; Types

; `val` or `var` in the primary constructor
(class_parameter
  (binding_pattern_kind)
  .
  (simple_identifier) @name
  .
  (_) @type
  .
  (_)? @value) @field
((class_body
  (property_declaration
    (variable_declaration
      (simple_identifier) @name
      [(user_type) (nullable_type) (function_type)]? @type)
    .
    (_)? @value) @field)
  (#not-match? @value "^(by|get|set)\\b"))
((enum_class_body
  (property_declaration
    (variable_declaration
      (simple_identifier) @name
      [(user_type) (nullable_type) (function_type)]? @type)
    .
    (_)? @value) @field)
  (#not-match? @value "^(by|get|set)\\b"))
(enum_entry
  (simple_identifier) @name) @field
; (a getter after it is no value)
((source_file
  (property_declaration
    (variable_declaration
      (simple_identifier) @name
      [(user_type) (nullable_type) (function_type)]? @type)
    .
    (_)? @value) @variable)
  (#not-match? @value "^(by|get|set)\\b"))

; it names what it takes, and keeps nothing
(function_type) @signature

((call_expression
  .
  (simple_identifier) @type
  (call_suffix)) @make
  (#match? @type "^_*[A-Z]"))
((call_expression
  .
  (navigation_expression
    (navigation_suffix (simple_identifier) @_name) .) @type
  (call_suffix)) @make
  (#match? @_name "^_*[A-Z]"))
(object_literal
  (delegation_specifier
    [
      (user_type) @type
      (constructor_invocation (user_type) @type)
    ])) @make
; `Type.of()`
((call_expression
  .
  (navigation_expression
    .
    (simple_identifier) @type
    .
    (navigation_suffix (simple_identifier) @name))) @make.through
  (#match? @type "^_*[A-Z]")
  (#not-match? @name "^_*[A-Z]"))

; `fun Type.more()`
(function_declaration
  (receiver_type
    [
      (user_type) @type
      (nullable_type (user_type) @type)
    ])) @own

(class_declaration
  (delegation_specifier
    [
      (user_type) @type @kind
      (constructor_invocation (user_type) @type @kind)
      (explicit_delegation (user_type) @type @kind)
    ]))
(object_declaration
  (delegation_specifier
    [
      (user_type) @type @kind
      (constructor_invocation (user_type) @type @kind)
      (explicit_delegation (user_type) @type @kind)
    ]))

; (without `val` or `var`)
(class_parameter
  .
  (simple_identifier) @name
  .
  (_) @type) @parameter
(parameter
  (simple_identifier) @name
  .
  (_) @type) @parameter
(function_declaration
  (function_value_parameters)
  .
  [(user_type) (nullable_type) (function_type)] @type @result)

(secondary_constructor) @constructor
(anonymous_initializer) @constructor

; Values

; named arguments of what is made, and of `copy`
((call_expression
  .
  (simple_identifier) @_type
  (call_suffix
    (value_arguments
      (value_argument
        .
        (simple_identifier) @name
        .
        (_) @value) @entry)))
  (#match? @_type "^_*[A-Z]"))
((call_expression
  .
  (navigation_expression
    (navigation_suffix (simple_identifier) @_copy) .)
  (call_suffix
    (value_arguments
      (value_argument
        .
        (simple_identifier) @name
        .
        (_) @value) @entry)))
  (#eq? @_copy "copy"))

(assignment
  (directly_assignable_expression) @to
  "="
  (_) @value) @assign
(assignment
  (directly_assignable_expression) @to
  ["+=" "-=" "*=" "/=" "%="]
  (_) @value) @update
(postfix_expression
  (_) @to
  ["++" "--"]) @update
(prefix_expression
  ["++" "--"]
  (_) @to) @update

; a local gets a value
(statements
  (property_declaration
    (variable_declaration (simple_identifier) @to)
    .
    (_) @value) @let)
(statements
  (property_declaration
    (multi_variable_declaration
      (variable_declaration (simple_identifier) @to))
    .
    (_) @value) @let)
(for_statement
  [
    (variable_declaration (simple_identifier) @to)
    (multi_variable_declaration (variable_declaration (simple_identifier) @to))
  ]
  .
  (_) @value) @let
(when_subject
  (variable_declaration (simple_identifier) @to)
  .
  (_) @value) @let

(indexing_suffix
  (_) @index)

; the collections of the standard library that change
((call_expression
  .
  (navigation_expression
    .
    (_) @to
    (navigation_suffix (simple_identifier) @_does) .)) @update
  (#any-of? @_does
    "add" "addAll" "addFirst" "addLast" "put" "putAll" "putIfAbsent" "getOrPut" "remove" "removeAll"
    "removeAt" "removeIf" "removeFirst" "removeLast" "removeFirstOrNull" "removeLastOrNull"
    "retainAll" "clear" "set" "offer" "poll" "push" "pop" "merge" "compute" "computeIfAbsent"
    "computeIfPresent" "sort" "sortBy" "sortByDescending" "sortDescending" "sortWith" "shuffle"
    "fill" "append" "insert" "getAndIncrement" "incrementAndGet" "getAndDecrement" "decrementAndGet"
    "getAndAdd" "addAndGet" "getAndSet" "compareAndSet" "getAndUpdate" "updateAndGet"))

(call_expression
  .
  (_) @function
  (call_suffix
    [(value_arguments) (annotated_lambda)] @arguments)) @call

; made for what it does, for nobody takes what it gives back
(statements
  (call_expression) @statement)
(control_structure_body
  (call_expression) @statement)

(if_expression
  condition: (_) @condition)
(while_statement
  .
  (_) @condition)
(do_while_statement
  (control_structure_body)
  .
  (_) @condition)
(when_subject
  (_) @condition .)
(when_condition
  (_) @condition)

(jump_expression
  ["return" "return@"]
  (_) @return .)
(function_body
  "="
  (_) @return)
(lambda_literal) @closure
(anonymous_function
  (function_body) @closure)

; `@SerialName("outside")` over a property
((class_parameter
  (modifiers
    (annotation
      (constructor_invocation
        (user_type) @_annotation
        (value_arguments (value_argument (string_literal) @value)))) @outside))
  (#not-any-of? @_annotation "Suppress" "Deprecated"))
((property_declaration
  (modifiers
    (annotation
      (constructor_invocation
        (user_type) @_annotation
        (value_arguments (value_argument (string_literal) @value)))) @outside))
  (#not-any-of? @_annotation "Suppress" "Deprecated"))

; it only looks at what it is called on, or waits for it, or writes a line of a log
((call_expression
  .
  (navigation_expression
    (navigation_suffix (simple_identifier) @_does) .)) @looks
  (#any-of? @_does
    "get" "getOrDefault" "getOrElse" "getOrNull" "getValue" "size" "count" "isEmpty" "isNotEmpty"
    "isBlank" "isNotBlank" "contains" "containsKey" "containsValue" "indexOf" "first" "firstOrNull"
    "last" "lastOrNull" "find" "any" "all" "none" "map" "filter" "sum" "sumOf" "toList" "toMap"
    "toSet" "toString" "hashCode" "equals" "compareTo" "joinToString" "startsWith" "endsWith"
    "substring" "copy" "iterator" "await" "join" "lock" "unlock" "trace" "debug" "info" "warn"
    "error"))
