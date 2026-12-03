(function_declarator
  declarator: [(identifier) (field_identifier)] @definition.function)

(preproc_function_def name: (identifier) @definition.function)

(preproc_def name: (identifier) @definition.constant)

(type_definition
  declarator: (type_identifier) @definition.type)

(struct_specifier
  name: (type_identifier) @definition.struct)

(enum_specifier
  name: (type_identifier) @definition.enum)

(union_specifier
  name: (type_identifier) @definition.struct)

; Codex (this fork): included headers, to resolve to files; call sites, to count the calls a
; server's call hierarchy didn't resolve.
(preproc_include path: [(string_literal) (system_lib_string)] @import)

(call_expression
  function: [
    (identifier) @name
    (field_expression field: (field_identifier) @name)
  ]) @reference.call

; The API browser (this fork): functions that are not `static` (a declaration in a header
; counts the same). The name is the function declarator's identifier, the definition itself.
(
  [
    (function_definition
      declarator: (function_declarator
        declarator: [(identifier) (field_identifier)] @public))
    (declaration
      declarator: (function_declarator
        declarator: [(identifier) (field_identifier)] @public))
  ] @_def
  (#not-match? @_def "^static"))
