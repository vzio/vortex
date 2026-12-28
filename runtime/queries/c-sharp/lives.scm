; What is done with types and values: see docs/reference/queries/lives.md.

(using_directive) @import
(namespace_declaration
  name: (_) @import @module)
(file_scoped_namespace_declaration
  name: (_) @import @module)
(comment) @comment
; (the name of a constructor or a finalizer is no use of its type)
(constructor_declaration
  name: (identifier) @import)
(destructor_declaration
  name: (identifier) @import)

; Types

(field_declaration
  (variable_declaration
    type: (_) @type
    (variable_declarator
      name: (identifier) @name
      ("=" . (_) @value)?))) @field
(event_field_declaration
  (variable_declaration
    type: (_) @type
    (variable_declarator
      name: (identifier) @name))) @field
(property_declaration
  type: (_) @type
  name: (identifier) @name
  accessors: (accessor_list)
  value: (_)? @value) @field
(enum_member_declaration
  name: (identifier) @name) @field
; the parameters of a record are its properties
(record_declaration
  (parameter_list
    (parameter
      type: (_) @type
      name: (identifier) @name) @field))

; they name what they take, and keep nothing
(delegate_declaration) @signature
(function_pointer_type) @signature
((generic_name
  (identifier) @_delegate) @signature
  (#any-of? @_delegate "Action" "Func" "Predicate" "Comparison" "Converter" "EventHandler"))

(object_creation_expression
  type: (_) @type) @make
; `new()`: the type is that of what gets it
(field_declaration
  (variable_declaration
    type: (_) @type
    (variable_declarator
      (implicit_object_creation_expression)))) @make
(local_declaration_statement
  (variable_declaration
    type: (_) @type
    (variable_declarator
      (implicit_object_creation_expression)))) @make
(property_declaration
  type: (_) @type
  value: (implicit_object_creation_expression)) @make
; `Type.Create()`
(invocation_expression
  function: (member_access_expression
    expression: (identifier) @type
    name: (identifier) @name)
  (#match? @type "^[A-Z]")) @make.through
; `new()` given back by a method that gives back its own class
((class_declaration
  name: (identifier) @_class
  body: (declaration_list
    (method_declaration
      returns: (identifier) @_returns
      body: [
        (block (return_statement (implicit_object_creation_expression) @make.self))
        (arrow_expression_clause (implicit_object_creation_expression) @make.self)
      ])))
  (#eq? @_class @_returns))

; an extension method stands outside of the type that it is a method of
(method_declaration
  parameters: (parameter_list
    .
    (parameter
      (modifier) @_this
      type: (_) @type))
  (#eq? @_this "this")) @own

(base_list
  [(identifier) (generic_name) (qualified_name)] @type) @kind
(primary_constructor_base_type
  type: (_) @type) @kind

; (those of a record are fields, told above)
([
  (method_declaration parameters: (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
  (constructor_declaration parameters: (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
  (local_function_statement parameters: (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
  (operator_declaration parameters: (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
  (lambda_expression parameters: (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
  (class_declaration (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
  (struct_declaration (parameter_list (parameter type: (_) @type name: (_) @name) @parameter))
])

(method_declaration
  returns: (_) @type) @result
(local_function_statement
  type: (_) @type) @result

(constructor_declaration) @constructor

; `using` runs `Dispose`; the runtime runs a finalizer
(destructor_declaration
  name: (identifier) @name) @end
((method_declaration
  name: (identifier) @name) @end
  (#any-of? @name "Dispose" "DisposeAsync"))

; Values

; `new T { Name = value }`
(initializer_expression
  (assignment_expression
    left: (identifier) @name @entry
    "="
    right: (_) @value))
(with_initializer
  (identifier) @name @entry
  .
  (_) @value)

(assignment_expression
  left: (_) @to
  "="
  right: (_) @value) @assign
; (each name of `(a, b) = c`)
(assignment_expression
  left: (tuple_expression (argument (_) @to))
  "="
  right: (_) @value) @assign
((assignment_expression
  left: (_) @to
  operator: _ @_operator
  right: (_) @value) @update
  (#not-eq? @_operator "="))
(postfix_unary_expression
  (_) @to
  ["++" "--"]) @update
(prefix_unary_expression
  ["++" "--"]
  (_) @to) @update

(local_declaration_statement
  (variable_declaration
    (variable_declarator
      name: (_) @to
      "="
      (_) @value) @let))
(for_statement
  initializer: (variable_declaration
    (variable_declarator
      name: (_) @to
      "="
      (_) @value) @let))
(using_statement
  (variable_declaration
    (variable_declarator
      name: (_) @to
      "="
      (_) @value) @let))
(foreach_statement
  left: (_) @to
  right: (_) @value) @let
(is_pattern_expression
  expression: (_) @value
  pattern: (declaration_pattern
    name: (identifier) @to)) @let

(argument
  "ref"
  (_) @value) @lend
(argument
  "out"
  [(identifier) (member_access_expression)] @to) @assign
(element_access_expression
  subscript: (bracketed_argument_list
    (argument (_) @index)))

; the collections of the standard library that change
(invocation_expression
  function: [
    (member_access_expression
      expression: (_) @to
      name: [
        (identifier) @_does
        (generic_name (identifier) @_does)
      ])
    (conditional_access_expression
      condition: (_) @to
      (member_binding_expression
        name: (identifier) @_does))
  ]
  (#any-of? @_does
    "Add" "AddRange" "AddFirst" "AddLast" "AddOrUpdate" "AppendFormat" "AppendLine" "Clear"
    "Dequeue" "Enqueue" "ExceptWith" "GetOrAdd" "Insert" "InsertRange" "IntersectWith" "Pop"
    "Push" "Remove" "RemoveAll" "RemoveAt" "RemoveFirst" "RemoveLast" "RemoveRange" "SetValue"
    "Sort" "SymmetricExceptWith" "TryAdd" "TryDequeue" "TryPop" "TryRemove" "TryUpdate"
    "UnionWith")) @update

(invocation_expression
  function: (_) @function
  arguments: (_) @arguments) @call
(object_creation_expression
  type: (_) @function
  arguments: (argument_list) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  [
    (invocation_expression) @statement
    (await_expression (invocation_expression) @statement)
  ])

(if_statement
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(do_statement
  condition: (_) @condition)
(for_statement
  condition: (_) @condition)
(switch_statement
  value: (_) @condition)
(switch_section
  (constant_pattern) @condition)
(switch_expression
  .
  (_) @condition)
(when_clause
  (_) @condition)
(catch_filter_clause
  (_) @condition)
(conditional_expression
  condition: (_) @condition)

(return_statement (_) @return)
(yield_statement (_) @return)
(arrow_expression_clause (_) @return)

(lambda_expression
  body: (_) @closure)
(anonymous_method_expression
  (block) @closure)
(local_function_statement
  body: (_) @closure)

; it only looks at what it is called on, or waits for it
((invocation_expression
  function: [
    (member_access_expression
      name: [
        (identifier) @_does
        (generic_name (identifier) @_does)
      ])
    (conditional_access_expression
      (member_binding_expression
        name: (identifier) @_does))
  ]) @looks
  (#any-of? @_does
    "Aggregate" "All" "Any" "CompareTo" "Concat" "ConfigureAwait" "Contains" "ContainsKey"
    "ContainsValue" "Count" "EndsWith" "Equals" "Exists" "Find" "FindIndex" "First"
    "FirstOrDefault" "GetEnumerator" "GetHashCode" "GetType" "GetValueOrDefault" "GroupBy"
    "IndexOf" "Join" "Last" "LastOrDefault" "Max" "Min" "OrderBy" "Peek" "Select" "Single"
    "SingleOrDefault" "Split" "StartsWith" "Substring" "Sum" "ToArray" "ToDictionary" "ToList"
    "ToLower" "ToString" "ToUpper" "Trim" "TryGetValue" "TryPeek" "Where"))

; `[JsonPropertyName("outside")]` over a field or a property
(field_declaration
  (attribute_list
    (attribute
      (attribute_argument_list
        (attribute_argument
          (string_literal) @value)))) @outside)
(property_declaration
  (attribute_list
    (attribute
      (attribute_argument_list
        (attribute_argument
          (string_literal) @value)))) @outside)
; (ends the outside names of the declaration before, which stand inside of it)
(field_declaration
  (attribute_list)
  (variable_declaration
    (variable_declarator
      name: (identifier) @looks)))
(property_declaration
  (attribute_list)
  name: (identifier) @looks)

(string_literal) @text
(verbatim_string_literal) @text
(raw_string_literal) @text
(interpolated_string_expression
  (string_content) @text)
