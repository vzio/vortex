; What is done with types and values: see docs/reference/queries/lives.md.

; Types

(field_definition
  property: [(property_identifier) (private_property_identifier)] @name
  value: (_)? @value) @field

; without declarations of its own, the constructor says what a class has
((method_definition
  name: (property_identifier) @_constructor
  body: (statement_block
    (expression_statement
      (assignment_expression
        left: (member_expression
          object: (this)
          property: [(property_identifier) (private_property_identifier)] @name)
        right: (_) @value) @field)))
  (#eq? @_constructor "constructor"))

(variable_declarator
  name: (identifier) @name
  value: (_)? @value) @variable

(class_heritage
  [(identifier) (member_expression)] @type) @kind

; a method given to the class after its declaration
((assignment_expression
  left: (member_expression
    object: (member_expression
      object: (identifier) @type
      property: (property_identifier) @_prototype))
  right: [(function_expression) (arrow_function)]) @own
  (#eq? @_prototype "prototype"))

; a field of the class that says what its decorator calls it
(field_definition
  decorator: (decorator
    (call_expression
      arguments: (arguments
        [
          (string) @value
          (object (pair value: (string) @value))
        ])))) @outside
