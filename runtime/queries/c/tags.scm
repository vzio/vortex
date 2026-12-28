(function_declarator
  declarator: [(identifier) (field_identifier)] @definition.function)

(preproc_function_def name: (identifier) @definition.function)

(preproc_def name: (identifier) @definition.constant)

(type_definition
  declarator: (type_identifier) @definition.type)

(struct_specifier
  name: (type_identifier) @name
  body: (field_declaration_list)) @definition.struct

(enum_specifier
  name: (type_identifier) @name
  body: (enumerator_list)) @definition.enum

(union_specifier
  name: (type_identifier) @name
  body: (field_declaration_list)) @definition.struct

; Codex (this fork): included headers, to resolve to files; call sites, to count the calls a
; server's call hierarchy didn't resolve.
(preproc_include path: [(string_literal) (system_lib_string)] @import)

(call_expression
  function: [
    (identifier) @name
    (field_expression field: (field_identifier) @name)
  ]) @reference.call

; `@entry`: where the program starts, a definition of `main` or of its Windows forms, outside
; every class and namespace.
([
  (translation_unit
    (function_definition
      declarator: (function_declarator
        declarator: (identifier) @entry)))
  (preproc_if
    (function_definition
      declarator: (function_declarator
        declarator: (identifier) @entry)))
  (preproc_ifdef
    (function_definition
      declarator: (function_declarator
        declarator: (identifier) @entry)))
  (preproc_else
    (function_definition
      declarator: (function_declarator
        declarator: (identifier) @entry)))
  (preproc_elif
    (function_definition
      declarator: (function_declarator
        declarator: (identifier) @entry)))
]
  (#any-of? @entry "main" "wmain" "WinMain" "wWinMain"))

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

; Codex: `@branches` is a function with a body, `@branch` a decision in it.
(function_definition
  declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name)
  body: (compound_statement)) @branches
(function_definition
  declarator: (pointer_declarator declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name))
  body: (compound_statement)) @branches
(function_definition
  declarator: (pointer_declarator declarator: (pointer_declarator declarator: (function_declarator declarator: [(identifier) (field_identifier)] @name)))
  body: (compound_statement)) @branches

(if_statement "if" @branch)
(for_statement "for" @branch condition: (_))
(while_statement "while" @branch)
(do_statement "do" @branch)
(case_statement "case" @branch)
(conditional_expression "?" @branch)
(binary_expression ["&&" "||"] @branch)
