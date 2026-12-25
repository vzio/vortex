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

; Tests: the functions that `go test` runs, told by their names and what they take.
((function_declaration
  name: (identifier) @name
  parameters: (parameter_list
    (parameter_declaration
      type: (pointer_type
        (qualified_type
          package: (package_identifier) @_package
          name: (type_identifier) @_type))))) @test
  (#match? @name "^(Test|Benchmark|Fuzz)($|[^a-z])")
  (#eq? @_package "testing")
  (#any-of? @_type "T" "B" "F" "M"))

((function_declaration
  name: (identifier) @name
  parameters: (parameter_list) @_parameters) @test
  (#match? @name "^Example($|[^a-z])")
  (#match? @_parameters "^\\(\\s*\\)$"))

; Codex (this fork): imported packages, to resolve to files.
(import_spec path: (interpreted_string_literal) @import)

; `@entry`: where the program starts: `func main()` of `package main`, and the exported
; functions with the parameters of an HTTP handler.
(source_file
  (package_clause
    (package_identifier) @_package)
  (function_declaration
    name: (identifier) @entry
    !type_parameters
    parameters: (parameter_list) @_parameters
    !result)
  (#eq? @_package "main")
  (#eq? @entry "main")
  (#eq? @_parameters "()"))

; each parameter alone in its declaration: `a, b http.ResponseWriter` is two of them
(source_file
  (function_declaration
    name: (identifier) @entry
    !type_parameters
    parameters: (parameter_list
      .
      (parameter_declaration
        type: (qualified_type) @_writer) @_first
      .
      (parameter_declaration
        type: (pointer_type
          (qualified_type) @_request)) @_second
      .)
    !result)
  (#match? @entry "^[A-Z]")
  (#eq? @_writer "http.ResponseWriter")
  (#eq? @_request "http.Request")
  (#not-match? @_first ",")
  (#not-match? @_second ","))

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

; Codex: `@branches` is a function with a body, `@branch` a decision in it.
(function_declaration name: (identifier) @name body: (block)) @branches
(method_declaration name: (field_identifier) @name body: (block)) @branches

(if_statement "if" @branch)
; not a bare `for {}`
(for_statement "for" @branch . (_) . (block))
(expression_case "case" @branch)
(type_case "case" @branch)
(communication_case "case" @branch)
(binary_expression ["&&" "||"] @branch)
