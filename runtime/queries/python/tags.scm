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
