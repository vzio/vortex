; What is done with types and values: see docs/reference/queries/lives.md.

(import_declaration) @import
(package_declaration) @import
(package_declaration [(identifier) (scoped_identifier)] @module)
(line_comment) @comment
(block_comment) @comment
(string_literal) @text

; Types

(field_declaration
  type: (_) @type
  declarator: (variable_declarator
    name: (identifier) @name
    value: (_)? @value)) @field
(constant_declaration
  type: (_) @type
  declarator: (variable_declarator
    name: (identifier) @name
    value: (_)? @value)) @field
(record_declaration
  parameters: (formal_parameters
    (formal_parameter
      type: (_) @type
      name: (identifier) @name) @field))
(enum_constant
  name: (identifier) @name) @field

(object_creation_expression
  type: (_) @type) @make
; `Type.of()`
((method_invocation
  object: [
    (identifier) @type
    (field_access field: (identifier) @_last) @type
  ]
  name: (identifier) @name) @make.through
  (#match? @type "(^|\\.)[A-Z]\\w*$"))

(superclass
  (_) @type @kind)
(super_interfaces
  (type_list (_) @type @kind))
(extends_interfaces
  (type_list (_) @type @kind))

; (the components of a record are its fields, and no parameters)
(method_declaration
  parameters: (formal_parameters
    (formal_parameter
      type: (_) @type
      name: (identifier) @name) @parameter))
(constructor_declaration
  parameters: (formal_parameters
    (formal_parameter
      type: (_) @type
      name: (identifier) @name) @parameter))
(lambda_expression
  parameters: (formal_parameters
    (formal_parameter
      type: (_) @type
      name: (identifier) @name) @parameter))
(spread_parameter
  .
  (modifiers)?
  .
  (_) @type
  (variable_declarator name: (identifier) @name)) @parameter
(method_declaration
  type: (_) @type) @result

(constructor_declaration) @constructor
(compact_constructor_declaration) @constructor
; the name of a constructor is the type's own, and keeps and takes nothing
(constructor_declaration
  name: (identifier) @type) @own
(compact_constructor_declaration
  name: (identifier) @type) @own

; try-with-resources runs `close`, and the collector of old `finalize`
((class_declaration
  interfaces: (super_interfaces (type_list (type_identifier) @_closes))
  body: (class_body
    (method_declaration
      name: (identifier) @name
      parameters: (formal_parameters) @_none) @end))
  (#any-of? @_closes "AutoCloseable" "Closeable")
  (#eq? @name "close")
  (#eq? @_none "()"))
((method_declaration
  name: (identifier) @name
  parameters: (formal_parameters) @_none) @end
  (#eq? @name "finalize")
  (#eq? @_none "()"))

; Values

((assignment_expression
  left: (_) @to
  operator: "="
  right: (_) @value) @assign)
((assignment_expression
  left: (_) @to
  operator: _ @_operator
  right: (_) @value) @update
  (#not-eq? @_operator "="))
(update_expression
  [(identifier) (field_access) (array_access)] @to) @update

(local_variable_declaration
  declarator: (variable_declarator
    name: (identifier) @to
    value: (_) @value) @let)
(enhanced_for_statement
  name: (identifier) @to
  value: (_) @value) @let
(resource
  name: (identifier) @to
  value: (_) @value) @let
(instanceof_expression
  left: (_) @value
  name: (identifier) @to) @let

(array_access
  index: (_) @index)

; the collections of the standard library that change
((method_invocation
  object: (_) @to
  name: (identifier) @_does) @update
  (#any-of? @_does
    "add" "addAll" "addFirst" "addLast" "put" "putAll" "putIfAbsent" "remove" "removeAll" "removeIf"
    "removeFirst" "removeLast" "retainAll" "clear" "set" "offer" "offerFirst" "offerLast" "poll"
    "pollFirst" "pollLast" "push" "pop" "merge" "compute" "computeIfAbsent" "computeIfPresent"
    "sort" "append" "insert" "delete" "deleteCharAt" "setCharAt" "setLength" "drainTo"
    "getAndIncrement" "incrementAndGet" "getAndDecrement" "decrementAndGet" "getAndAdd" "addAndGet"
    "getAndSet" "compareAndSet" "lazySet" "getAndUpdate" "updateAndGet" "accumulateAndGet"
    "increment" "decrement"))
; (a text gives another one back: these change only where nobody takes what they give)
((expression_statement
  (method_invocation
    object: (_) @to
    name: (identifier) @_does) @update)
  (#any-of? @_does "replace" "replaceAll" "reverse"))
((method_invocation
  object: (identifier) @_class
  name: (identifier) @_does
  arguments: (argument_list . (_) @to)) @update
  (#any-of? @_class "Collections" "Arrays")
  (#any-of? @_does "sort" "reverse" "shuffle" "swap" "fill" "addAll" "rotate" "parallelSort"))

(method_invocation
  object: (_) @function
  name: (identifier) @function
  arguments: (_) @arguments) @call
(method_invocation
  !object
  name: (identifier) @function
  arguments: (_) @arguments) @call
(object_creation_expression
  type: (_) @function
  arguments: (_) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  (method_invocation) @statement)

(if_statement
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(do_statement
  condition: (_) @condition)
(for_statement
  condition: (_) @condition)
(switch_expression
  condition: (_) @condition)
(switch_label
  (_) @condition)
(guard
  (_) @condition)
(ternary_expression
  condition: (_) @condition)

(return_statement
  (_) @return)
(lambda_expression
  body: (_) @closure)

; `@JsonProperty("outside")`, `@Column(name = "outside")` over a field
((field_declaration
  (modifiers
    (annotation
      name: (_) @_annotation
      arguments: (annotation_argument_list
        [
          (string_literal) @value
          (element_value_pair value: (string_literal) @value)
        ])) @outside))
  (#not-any-of? @_annotation "SuppressWarnings" "Deprecated"))

; it only looks at what it is called on, or waits for it, or writes a line of a log
((method_invocation
  name: (identifier) @_does) @looks
  (#any-of? @_does
    "get" "getOrDefault" "getFirst" "getLast" "peek" "size" "length" "isEmpty" "contains"
    "containsKey" "containsValue" "keySet" "values" "entrySet" "equals" "hashCode" "toString"
    "compareTo" "charAt" "indexOf" "substring" "startsWith" "endsWith" "stream" "iterator" "isPresent"
    "orElse" "orElseThrow" "orElseGet" "map" "filter" "ordinal" "name" "getClass" "intValue"
    "longValue" "join" "await" "lock" "unlock" "notify" "notifyAll" "trace" "debug" "info" "warn"
    "error"))
