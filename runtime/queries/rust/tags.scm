(struct_item
  name: (type_identifier) @name) @definition.struct

(const_item
  name: (identifier) @name) @definition.constant

(trait_item
  name: (type_identifier) @name) @definition.interface

(function_item
  name: (identifier) @name) @definition.function

(function_signature_item
  name: (identifier) @name) @definition.function

(enum_item
  name: (type_identifier) @name) @definition.enum

(enum_variant
  name: (identifier) @name) @definition.struct

(type_item
  name: (type_identifier) @name) @definition.type

(mod_item
  name: (identifier) @name) @definition.module

(macro_definition
  name: (identifier) @name) @definition.macro

; The API browser (this fork): names of items with a visibility modifier (`pub`, `pub(crate)`).
(_
  (visibility_modifier)
  name: (_) @public)

; Of those, the ones that other packages don't see (`pub(crate)`, `pub(super)`).
((_
  (visibility_modifier) @_visibility
  name: (_) @public.package)
  (#not-eq? @_visibility "pub"))

; Codex (this fork): `@import` is where to ask a language server for the definition of what a
; file imports (each name of a `use` list, a `mod x;`); `@reference.call` is a call site, to
; count the calls a server's call hierarchy didn't resolve. Without a definition, other users of
; this query skip them.

(use_declaration argument: (identifier) @import)
(use_declaration argument: (scoped_identifier name: (identifier) @import))
(use_declaration argument: (use_as_clause path: (identifier) @import))
(use_declaration argument: (use_as_clause path: (scoped_identifier name: (identifier) @import)))
(use_list (identifier) @import)
(use_list (scoped_identifier name: (identifier) @import))
(use_list (use_as_clause path: (identifier) @import))
(use_list (use_as_clause path: (scoped_identifier name: (identifier) @import)))
(use_wildcard (scoped_identifier name: (identifier) @import))
(use_wildcard (identifier) @import)
(mod_item name: (identifier) @import !body)

(call_expression
  function: [
    (identifier) @name
    (scoped_identifier name: (identifier) @name)
    (field_expression field: (field_identifier) @name)
    (generic_function
      function: [
        (identifier) @name
        (scoped_identifier name: (identifier) @name)
        (field_expression field: (field_identifier) @name)
      ])
  ]) @reference.call
