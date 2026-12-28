; inherits: c

(function_declarator
  declarator: (qualified_identifier name: (identifier) @definition.function))

(class_specifier
  name: (type_identifier) @name
  body: (field_declaration_list)) @definition.class

(namespace_definition
  name: (namespace_identifier) @definition.module)

(concept_definition
  name: (identifier) @definition.interface)

; Codex: the functions and decisions that C++ has on top of C's.
(function_definition
  declarator: (function_declarator declarator: (qualified_identifier name: (identifier) @name))
  body: (compound_statement)) @branches
(function_definition
  declarator: (function_declarator declarator: (qualified_identifier name: (qualified_identifier name: (identifier) @name)))
  body: (compound_statement)) @branches
(function_definition
  declarator: (pointer_declarator declarator: (function_declarator declarator: (qualified_identifier name: (identifier) @name)))
  body: (compound_statement)) @branches
(function_definition
  declarator: (reference_declarator (function_declarator declarator: [(identifier) (field_identifier)] @name))
  body: (compound_statement)) @branches
(function_definition
  declarator: (reference_declarator (function_declarator declarator: (qualified_identifier name: (identifier) @name)))
  body: (compound_statement)) @branches

(for_range_loop "for" @branch)
(catch_clause "catch" @branch)
(binary_expression ["and" "or"] @branch)

(alias_declaration
  name: (type_identifier) @definition.type)

; Tests of GoogleTest, which parse as functions without a return type, and of Catch2, which parse
; as a call followed by a block.
((function_definition
  !type
  declarator: (function_declarator
    declarator: (identifier) @name)) @test
  (#any-of? @name "TEST" "TEST_F" "TEST_P" "TYPED_TEST" "TYPED_TEST_P"))

(
  (expression_statement
    (call_expression
      function: (identifier) @_macro
      arguments: [
        (argument_list . (string_literal (string_content) @name))
        (argument_list . (identifier) . (string_literal (string_content) @name))
      ])) @test
  .
  (compound_statement) @test
  (#any-of? @_macro "TEST_CASE" "TEST_CASE_METHOD" "TEMPLATE_TEST_CASE" "SCENARIO"))
