(function_signature
  name: (identifier) @name) @definition.function

(method_signature
  name: (property_identifier) @name) @definition.method

(abstract_method_signature
  name: (property_identifier) @name) @definition.method

(abstract_class_declaration
  name: (type_identifier) @name) @definition.class

(module
  name: (identifier) @name) @definition.module

(interface_declaration
  name: (type_identifier) @name) @definition.interface

(type_annotation
  (type_identifier) @name) @reference.type

(new_expression
  constructor: (identifier) @name) @reference.class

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

; Codex (this fork): imported modules, to resolve to files; call sites, to count the calls a
; server's call hierarchy didn't resolve.

(import_statement source: (string (string_fragment) @import))
(export_statement source: (string (string_fragment) @import))

(call_expression
  function: [
    (identifier) @name
    (member_expression property: (property_identifier) @name)
  ]) @reference.call
