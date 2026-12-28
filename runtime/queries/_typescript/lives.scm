; What is done with types and values: see docs/reference/queries/lives.md.

; Types

(public_field_definition
  name: [(property_identifier) (private_property_identifier)] @name
  type: (type_annotation (_) @type)?
  value: (_)? @value) @field
; without a type of its own, what it is made with says what it keeps: `new Map<string, T>()`
(public_field_definition
  !type
  name: [(property_identifier) (private_property_identifier)] @name
  value: (new_expression
    type_arguments: (_)) @type @value) @field
(interface_body
  (property_signature
    name: [(property_identifier) (private_property_identifier)] @name
    type: (type_annotation (_) @type)?) @field)
(type_alias_declaration
  value: (object_type
    (property_signature
      name: [(property_identifier) (private_property_identifier)] @name
      type: (type_annotation (_) @type)?) @field))
(enum_body
  name: [(property_identifier) (private_property_identifier)] @name @field)
(enum_assignment
  name: [(property_identifier) (private_property_identifier)] @name
  value: (_) @value) @field

; a parameter of the constructor that is a field: `private readonly pool: Pool`
([
  (required_parameter
    pattern: (identifier) @name
    type: (type_annotation (_) @type)?
    value: (_)? @value)
  (optional_parameter
    pattern: (identifier) @name
    type: (type_annotation (_) @type)?)
] @field
  (#match? @field "^(@\\S+\\s+)*(public|private|protected|readonly|override)\\s"))

(variable_declarator
  name: (identifier) @name
  type: (type_annotation (_) @type)?
  value: (_)? @value) @variable

; an object that is said to be of a type makes one
(variable_declarator
  type: (type_annotation [(type_identifier) (generic_type)] @type)
  value: (object)) @make
(public_field_definition
  type: (type_annotation [(type_identifier) (generic_type)] @type)
  value: (object)) @make
(as_expression
  (object)
  [(type_identifier) (generic_type)] @type) @make
(satisfies_expression
  (object)
  [(type_identifier) (generic_type)] @type) @make

; they name what they take, and keep nothing
(function_type) @signature
(constructor_type) @signature

(extends_clause
  value: [(identifier) (member_expression)] @type) @kind
(implements_clause
  (_) @type) @kind
(extends_type_clause
  type: (_) @type) @kind

([
  (required_parameter
    pattern: (identifier) @name
    type: (type_annotation (_) @type))
  (optional_parameter
    pattern: (identifier) @name
    type: (type_annotation (_) @type))
] @parameter
  (#not-match? @parameter "^(@\\S+\\s+)*(public|private|protected|readonly|override)\\s"))

(function_declaration
  return_type: (type_annotation (_) @type)) @result
(method_definition
  return_type: (type_annotation (_) @type)) @result
(method_signature
  return_type: (type_annotation (_) @type)) @result
(arrow_function
  return_type: (type_annotation (_) @type)) @result

; a field that says what its decorator calls it
(public_field_definition
  decorator: (decorator
    (call_expression
      arguments: (arguments
        [
          (string) @value
          (object (pair value: (string) @value))
        ])))) @outside
