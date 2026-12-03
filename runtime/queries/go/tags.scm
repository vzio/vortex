(
  (comment)* @doc
  .
  (function_declaration
    name: (identifier) @name) @definition.function
  (#strip! @doc "^//\\s*")
  (#select-adjacent! @doc @definition.function)
)

(
  (comment)* @doc
  .
  (method_declaration
    name: (field_identifier) @name) @definition.method
  (#strip! @doc "^//\\s*")
  (#select-adjacent! @doc @definition.method)
)

(call_expression
  function: [
    (identifier) @name
    (parenthesized_expression (identifier) @name)
    (selector_expression field: (field_identifier) @name)
    (parenthesized_expression (selector_expression field: (field_identifier) @name))
  ]) @reference.call

(const_spec
  name: (identifier) @name) @definition.constant

(type_spec
  name: (type_identifier) @name) @definition.type

(type_alias
  name: (type_identifier) @name) @definition.type

(type_identifier) @name @reference.type

; Codex (this fork): imported packages, to resolve to files.
(import_spec path: (interpreted_string_literal) @import)

; The API browser (this fork): exported names start with an uppercase letter.
(function_declaration
  name: (identifier) @public
  (#match? @public "^[A-Z]"))

(method_declaration
  name: (field_identifier) @public
  (#match? @public "^[A-Z]"))

(const_spec
  name: (identifier) @public
  (#match? @public "^[A-Z]"))

(type_spec
  name: (type_identifier) @public
  (#match? @public "^[A-Z]"))

(type_alias
  name: (type_identifier) @public
  (#match? @public "^[A-Z]"))
