(
  (comment)* @doc
  .
  (method_definition
    name: [(property_identifier) (private_property_identifier)] @name) @definition.method
  (#not-eq? @name "constructor")
  (#strip! @doc "^[\\s\\*/]+|^[\\s\\*/]$")
  (#select-adjacent! @doc @definition.method)
)

(
  (comment)* @doc
  .
  [
    (class
      name: (_) @name)
    (class_declaration
      name: (_) @name)
  ] @definition.class
  (#strip! @doc "^[\\s\\*/]+|^[\\s\\*/]$")
  (#select-adjacent! @doc @definition.class)
)

(
  (comment)* @doc
  .
  [
    (function_expression
      name: (identifier) @name)
    (function_declaration
      name: (identifier) @name)
    (generator_function
      name: (identifier) @name)
    (generator_function_declaration
      name: (identifier) @name)
  ] @definition.function
  (#strip! @doc "^[\\s\\*/]+|^[\\s\\*/]$")
  (#select-adjacent! @doc @definition.function)
)

(
  (comment)* @doc
  .
  (lexical_declaration
    (variable_declarator
      name: (identifier) @name
      value: [(arrow_function) (function_expression)]) @definition.function)
  (#strip! @doc "^[\\s\\*/]+|^[\\s\\*/]$")
  (#select-adjacent! @doc @definition.function)
)

(
  (comment)* @doc
  .
  (variable_declaration
    (variable_declarator
      name: (identifier) @name
      value: [(arrow_function) (function_expression)]) @definition.function)
  (#strip! @doc "^[\\s\\*/]+|^[\\s\\*/]$")
  (#select-adjacent! @doc @definition.function)
)

(assignment_expression
  left: [
    (identifier) @name
    (member_expression
      property: [(property_identifier) (private_property_identifier)] @name)
  ]
  right: [(arrow_function) (function_expression)]
) @definition.function

(field_definition
  property: [(property_identifier) (private_property_identifier)] @name
  value: [(arrow_function) (function_expression)]) @definition.method

(pair
  key: (property_identifier) @name
  value: [(arrow_function) (function_expression)]) @definition.function

(
  (call_expression
    function: (identifier) @name) @reference.call
  (#not-match? @name "^(require)$")
)

(call_expression
  function: (member_expression
    property: [(property_identifier) (private_property_identifier)] @name)
  arguments: (_) @reference.call)

(new_expression
  constructor: (_) @name) @reference.class

; Tests: a call of `describe`, `it`, `test` or `suite` that is a statement of its own, also as
; `it.only` or `describe.each(table)`. Its first argument is the test's title, or what it
; describes, followed by the function that tests it.
((expression_statement
  (call_expression
    function: [
      (identifier)
      (member_expression)
      (call_expression function: (member_expression))
    ] @_test
    arguments: [
      (arguments . [(string) (template_string)])
      (arguments . [(identifier) (member_expression)] . [(arrow_function) (function_expression)])
    ])) @test
  (#match? @_test "^(describe|it|test|suite|xdescribe|xit)(\\s*\\.\\s*(only|skip|each|todo|failing|concurrent|sequential|serial|parallel|fixme|describe)\\b){0,2}\\s*($|[(`])"))

; The API browser (this fork): names of exported declarations (`export function f`,
; `export class C`, `export default function f`, `export const x = ...`).
(export_statement
  declaration: (_
    name: (_) @public))

(export_statement
  declaration: [
    (lexical_declaration (variable_declarator name: (identifier) @public))
    (variable_declaration (variable_declarator name: (identifier) @public))
  ])
