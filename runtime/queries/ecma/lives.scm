; What is done with types and values: see docs/reference/queries/lives.md.
; Shared by JavaScript and TypeScript: see the README.md here.

(import_statement) @import
(export_statement source: (_)) @import
(export_clause) @import
(export_statement value: (identifier)) @import
((variable_declarator
  value: (call_expression
    function: (identifier) @_require)) @import
  (#eq? @_require "require"))
(comment) @comment

; Types

(new_expression
  constructor: (_) @type) @make
; `Type.create()`
(call_expression
  function: (member_expression
    object: (identifier) @type
    property: (property_identifier) @name)
  (#match? @type "^[A-Z]")) @make.through
; `new this()` in a static method
(new_expression
  constructor: (this)) @make.self

(method_definition
  name: (property_identifier) @_constructor
  (#eq? @_constructor "constructor")) @constructor

; `using` runs it
((method_definition
  name: (computed_property_name) @name) @end
  (#match? @name "Symbol\\.(asyncD|d)ispose"))

; Values

(pair
  key: (property_identifier) @name
  value: (_) @value) @entry
(object
  (shorthand_property_identifier) @name @entry @value)

(assignment_expression
  left: [(identifier) (member_expression) (subscript_expression)] @to
  right: (_) @value) @assign
(assignment_expression
  left: (array_pattern (_) @to)
  right: (_) @value) @assign
(augmented_assignment_expression
  left: (_) @to
  right: (_) @value) @update
(update_expression
  argument: (_) @to) @update
(unary_expression
  operator: "delete"
  argument: (_) @to) @update

(variable_declarator
  name: [(identifier) (array_pattern)] @to
  value: (_) @value) @let
; (a key of a pattern is read, the name that it gets is what is declared)
(variable_declarator
  name: (object_pattern
    [
      (pair_pattern value: (_) @to)
      (rest_pattern (_) @to)
    ])
  value: (_) @value) @let
(for_in_statement
  left: (_) @to
  right: (_) @value) @let

(subscript_expression
  index: (_) @index)

; the collections of the language that change
(call_expression
  function: (member_expression
    object: (_) @to
    property: (property_identifier) @_does)
  (#any-of? @_does
    "push" "pop" "shift" "unshift" "splice" "sort" "reverse" "fill" "copyWithin" "set" "delete"
    "clear" "add")) @update
(call_expression
  function: (member_expression
    object: (identifier) @_of
    property: (property_identifier) @_does)
  arguments: (arguments . (_) @to)
  (#any-of? @_of "Object" "Reflect")
  (#any-of? @_does "assign" "defineProperty" "defineProperties" "set" "deleteProperty")) @update

(call_expression
  function: (_) @function
  arguments: (_) @arguments) @call
(new_expression
  constructor: (_) @function
  arguments: (arguments) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  [
    (call_expression) @statement
    (await_expression (call_expression) @statement)
    (unary_expression operator: "void" argument: (call_expression) @statement)
  ])

(if_statement
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(do_statement
  condition: (_) @condition)
(for_statement
  condition: (_) @condition)
(switch_statement
  value: (_) @condition)
(switch_case
  value: (_) @condition)
(ternary_expression
  condition: (_) @condition)

(return_statement (_) @return)
(yield_expression (_) @return)
; an arrow function without a block gives back its body
(arrow_function
  body: [
    (new_expression) (call_expression) (identifier) (member_expression) (object)
    (parenthesized_expression)
  ] @return)

(arrow_function
  body: (_) @closure)
(function_expression
  body: (_) @closure)
(generator_function
  body: (_) @closure)

; it only looks at what it is called on, or waits for it
((call_expression
  function: (member_expression
    property: (property_identifier) @_does)) @looks
  (#any-of? @_does
    "has" "get" "includes" "indexOf" "lastIndexOf" "find" "findIndex" "findLast" "findLastIndex"
    "some" "every" "filter" "map" "flatMap" "forEach" "reduce" "reduceRight" "join" "slice"
    "concat" "keys" "values" "entries" "at" "toString" "toJSON" "valueOf" "toFixed"
    "toLocaleString" "toISOString" "getTime" "startsWith" "endsWith" "trim" "split" "toLowerCase"
    "toUpperCase" "charAt" "charCodeAt" "substring" "padStart" "padEnd" "localeCompare" "then"
    "catch" "finally"))

(string) @text
; (what a template puts in is code)
(template_string
  (string_fragment) @text)
