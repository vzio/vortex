; Function definitions
(function_declaration
  name: [
    (identifier) @name
    (dot_index_expression field: (identifier) @name)
    (method_index_expression method: (identifier) @name)
  ]) @definition.function

; `x = function() ... end`, `M.x = function() ... end`
(assignment_statement
  (variable_list
    name: [
      (identifier) @name
      (dot_index_expression field: (identifier) @name)
    ])
  (expression_list
    value: (function_definition))) @definition.function

; Tests: busted's `describe` and `it`, as statements with a title.
([
  (chunk
    (function_call
      name: (identifier) @_test
      arguments: (arguments . (string))) @test)
  (block
    (function_call
      name: (identifier) @_test
      arguments: (arguments . (string))) @test)
]
  (#any-of? @_test "describe" "it"))

; Codex (this fork): required modules, to resolve to files; call sites, to count the calls a
; server's call hierarchy didn't resolve.
(function_call
  name: (identifier) @_require
  arguments: (arguments (string content: (string_content) @import))
  (#eq? @_require "require"))

(function_call
  name: [
    (identifier) @name
    (dot_index_expression field: (identifier) @name)
    (method_index_expression method: (identifier) @name)
  ]) @reference.call

; `@entry`: where the program starts: a `#!` line, and LÖVE's `love.load` and `love.run`.
(chunk
  (hash_bang_line) @entry)

(chunk
  (function_declaration
    name: (dot_index_expression
      table: (identifier) @_love
      field: (identifier) @entry))
  (#eq? @_love "love")
  (#any-of? @entry "load" "run"))

; The API browser (this fork): global and module functions are public, `local function` is not.
(
  (function_declaration
    name: [
      (identifier) @public
      (dot_index_expression field: (identifier) @public)
      (method_index_expression method: (identifier) @public)
    ]) @_def
  (#not-match? @_def "^local"))

; Codex: `@branches` is a function with a body, `@branch` a decision in it.
(function_declaration
  name: [
    (identifier) @name
    (dot_index_expression field: (identifier) @name)
    (method_index_expression method: (identifier) @name)
  ]) @branches
(assignment_statement
  (variable_list
    name: [
      (identifier) @name
      (dot_index_expression field: (identifier) @name)
    ])
  (expression_list
    value: (function_definition))) @branches

(if_statement "if" @branch)
(elseif_statement "elseif" @branch)
(while_statement "while" @branch)
(repeat_statement "repeat" @branch)
(for_statement "for" @branch)
(binary_expression ["and" "or"] @branch)
