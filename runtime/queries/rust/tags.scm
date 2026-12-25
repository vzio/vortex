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

; Tests: a function with a test attribute, and an item (or the whole file) that is compiled only
; for tests. A match starts at an attribute and takes the whole run of attributes and comments up
; to the item, so that those lines count as the test's. It doesn't start at a comment: a long run
; of them would be slow to match.
(
  (attribute_item) @_attribute @test
  .
  [(attribute_item) @_attribute (line_comment) (block_comment)]* @test
  .
  (function_item name: (identifier) @name) @test
  (#any-match? @_attribute "^#\\[\\s*(\\w+\\s*::\\s*)*(test|rstest|test_case|test_matrix|bench|proptest|property_test|quickcheck|wasm_bindgen_test|gtest)\\s*[\\](=]"))

(
  (attribute_item) @_attribute @test
  .
  [(attribute_item) @_attribute (line_comment) (block_comment)]* @test
  .
  [
    (function_item name: (identifier) @name)
    (mod_item name: (identifier) @name)
    (struct_item name: (type_identifier) @name)
    (enum_item name: (type_identifier) @name)
    (trait_item name: (type_identifier) @name)
    (type_item name: (type_identifier) @name)
    (const_item name: (identifier) @name)
    (static_item name: (identifier) @name)
    (macro_definition name: (identifier) @name)
    (impl_item)
    (use_declaration)
    (macro_invocation)
  ] @test
  ; `cfg(test)`, or `cfg(all(..))` with `test` among its own arguments
  (#any-match? @_attribute "^#\\[\\s*cfg\\s*\\(\\s*(test\\s*,?\\s*\\)|all\\s*\\(\\s*(([^()]|\\([^()]*\\))*,\\s*)?test\\s*[,)])"))

((source_file
  (inner_attribute_item) @_attribute) @test
  (#match? @_attribute "^#!\\[\\s*cfg\\s*\\(\\s*(test\\s*,?\\s*\\)|all\\s*\\(\\s*(([^()]|\\([^()]*\\))*,\\s*)?test\\s*[,)])"))

; The API browser (this fork): names of items with a visibility modifier (`pub`, `pub(crate)`).
(_
  (visibility_modifier)
  name: (_) @public)

; `@entry`: where the program starts, the `main` at the top level of the file.
(source_file
  (function_item
    name: (identifier) @entry)
  (#eq? @entry "main"))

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

; Codex: `@branches` is a function with a body, `@branch` a decision in it.
(function_item name: (identifier) @name) @branches

(if_expression "if" @branch)
(while_expression "while" @branch)
(for_expression "for" @branch)
; arms but `_`; an arm's guard is a decision of its own
((match_arm pattern: (match_pattern) @_pattern "=>" @branch)
  (#not-match? @_pattern "^_(\\s|$)"))
(match_pattern "if" @branch)
(let_declaration "else" @branch)
(binary_expression ["&&" "||"] @branch)
(let_chain "&&" @branch)
