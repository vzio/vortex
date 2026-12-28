(class_declaration
  name: (identifier) @name) @definition.class

(interface_declaration
  name: (identifier) @name) @definition.interface

(record_declaration
  name: (identifier) @name) @definition.class

(enum_declaration
  name: (identifier) @name) @definition.class

(method_declaration
  name: (identifier) @name) @definition.function

(constructor_declaration
  name: (identifier) @name) @definition.function

(compact_constructor_declaration
  name: (identifier) @name) @definition.function

(field_declaration
  declarator: (variable_declarator
    name: (identifier) @name)) @definition.constant

(enum_constant
  name: (identifier) @name) @definition.constant

; Tests: methods with a JUnit (or TestNG) test annotation, which is among their modifiers.
((method_declaration
  (modifiers
    [
      (marker_annotation name: [(identifier) @_annotation (scoped_identifier name: (identifier) @_annotation)])
      (annotation name: [(identifier) @_annotation (scoped_identifier name: (identifier) @_annotation)])
    ])
  name: (identifier) @name) @test
  (#any-of? @_annotation "Test" "ParameterizedTest" "RepeatedTest" "TestFactory" "TestTemplate"))

; The API browser (this fork): declarations with a `public` modifier.
(class_declaration
  (modifiers "public")
  name: (identifier) @public)

; `@entry`: where the program starts, `public static void main(String...)`.
(method_declaration
  (modifiers) @_modifiers
  type: (void_type)
  name: (identifier) @entry
  parameters: (formal_parameters
    .
    [
      (formal_parameter
        type: (array_type
          element: (type_identifier) @_string
          dimensions: (dimensions) @_dimensions))
      (formal_parameter
        type: (type_identifier) @_string
        dimensions: (dimensions) @_dimensions)
      (spread_parameter
        (type_identifier) @_string)
    ]
    .)
  (#match? @_modifiers "\\bpublic\\b")
  (#match? @_modifiers "\\bstatic\\b")
  (#eq? @entry "main")
  (#eq? @_string "String"))

(interface_declaration
  (modifiers "public")
  name: (identifier) @public)

(record_declaration
  (modifiers "public")
  name: (identifier) @public)

(enum_declaration
  (modifiers "public")
  name: (identifier) @public)

(method_declaration
  (modifiers "public")
  name: (identifier) @public)

(constructor_declaration
  (modifiers "public")
  name: (identifier) @public)

(field_declaration
  (modifiers "public")
  declarator: (variable_declarator
    name: (identifier) @public))

; Codex: `@branches` is a function with a body, `@branch` a decision in it.
(method_declaration name: (identifier) @name body: (block)) @branches
(constructor_declaration name: (identifier) @name) @branches
(compact_constructor_declaration name: (identifier) @name) @branches

(if_statement "if" @branch)
(for_statement "for" @branch condition: (_))
(enhanced_for_statement "for" @branch)
(while_statement "while" @branch)
(do_statement "do" @branch)
(switch_label "case" @branch)
(guard "when" @branch)
(catch_clause "catch" @branch)
(ternary_expression "?" @branch)
(binary_expression ["&&" "||"] @branch)
