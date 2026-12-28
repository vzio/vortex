(module (expression_statement (assignment left: (identifier) @name) @definition.constant))

(class_definition
  name: (identifier) @name) @definition.class

(function_definition
  name: (identifier) @name) @definition.function

(call
  function: [
      (identifier) @name
      (attribute
        attribute: (identifier) @name)
  ]) @reference.call

; Tests: `test_*` functions, `Test*` classes and subclasses of a `TestCase`, with their
; decorators.
((function_definition
  name: (identifier) @name) @test
  (#match? @name "^test_"))

((decorated_definition
  definition: (function_definition
    name: (identifier) @name)) @test
  (#match? @name "^test_"))

((class_definition
  name: (identifier) @name) @test
  (#match? @name "^Test"))

((decorated_definition
  definition: (class_definition
    name: (identifier) @name)) @test
  (#match? @name "^Test"))

((class_definition
  name: (identifier) @name
  superclasses: (argument_list
    [
      (identifier) @_base
      (attribute attribute: (identifier) @_base)
    ])) @test
  (#match? @_base "TestCase$"))

((decorated_definition
  definition: (class_definition
    name: (identifier) @name
    superclasses: (argument_list
      [
        (identifier) @_base
        (attribute attribute: (identifier) @_base)
      ]))) @test
  (#match? @_base "TestCase$"))

; The API browser (this fork): names without a leading underscore are public; dunder methods
; (`__init__`) count as public.
(class_definition
  name: (identifier) @public
  (#match? @public "^([^_]|__.*__$)"))

; `@entry`: where the program starts, the `if __name__ == "__main__":` of a module.
(module
  (if_statement
    condition: (comparison_operator) @entry)
  (#match? @entry "^(__name__\\s*==\\s*[\"']__main__[\"']|[\"']__main__[\"']\\s*==\\s*__name__)$"))

(function_definition
  name: (identifier) @public
  (#match? @public "^([^_]|__.*__$)"))

(module
  (expression_statement
    (assignment
      left: (identifier) @public
      (#match? @public "^([^_]|__.*__$)"))))

; Codex: `@branches` is a function with a body, `@branch` a decision in it.
(function_definition name: (identifier) @name) @branches

(if_statement "if" @branch)
(elif_clause "elif" @branch)
(for_statement "for" @branch)
(while_statement "while" @branch)
(for_in_clause "for" @branch)
; a comprehension's condition, and a case's guard
(if_clause "if" @branch)
(conditional_expression "if" @branch)
(boolean_operator ["and" "or"] @branch)
(except_clause "except" @branch)
((case_clause "case" @branch (case_pattern) @_pattern)
  (#not-eq? @_pattern "_"))

; Codex: `@doc` is a string that documents what it is in.
(module . (comment)* . (expression_statement (string) @doc))
(function_definition body: (block . (expression_statement (string) @doc)))
(class_definition body: (block . (expression_statement (string) @doc)))
