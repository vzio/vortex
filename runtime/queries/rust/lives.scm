; What is done with types and values: see docs/reference/queries/lives.md.

(use_declaration) @import
(line_comment) @comment
(block_comment) @comment

; Types

(field_declaration
  name: (_) @name
  type: (_) @type) @field
(ordered_field_declaration_list
  type: (_) @type @field)
(enum_variant
  name: (_) @name
  body: (_)? @type) @field

(static_item
  name: (_) @name
  type: (_) @type
  value: (_)? @value) @variable
(const_item
  name: (_) @name
  type: (_) @type
  value: (_)? @value) @variable

; it names what it takes, and keeps nothing
(function_type) @signature
(field_declaration
  type: (generic_type
    type: (_) @_marker) @signature
  (#any-of? @_marker "PhantomData" "marker::PhantomData" "std::marker::PhantomData"))

(struct_expression
  name: (_) @type) @make
(call_expression
  function: (identifier) @type
  (#match? @type "^[A-Z]")) @make
(call_expression
  function: (scoped_identifier
    path: (_) @type
    name: (_) @name)) @make.through

(impl_item
  trait: (_)? @as
  type: (_) @type) @own
(impl_item
  trait: (_) @type) @kind
(trait_item
  bounds: (_) @type) @kind

(parameter
  type: (_) @type) @parameter
(function_item
  return_type: (_) @type) @result
(function_signature_item
  return_type: (_) @type) @result

; how a method takes the thing that it is a method of
(self_parameter
  (self) @name) @self
; by value: the call uses it up
((self_parameter
  (self) @name) @uses-up
  (#not-match? @uses-up "&"))
(attribute_item
  (attribute
    (identifier) @_derive
    arguments: (token_tree
      (identifier) @_copy))
  (#eq? @_derive "derive")
  (#eq? @_copy "Copy")) @copied

(impl_item
  trait: (_) @_trait
  (#any-of? @_trait "Drop" "ops::Drop" "std::ops::Drop")) @end

; Values

(field_initializer
  field: (_) @name
  value: (_) @value) @entry
(shorthand_field_initializer
  (identifier) @name) @entry

(assignment_expression
  left: (_) @to
  right: (_) @value) @assign
(compound_assignment_expr
  left: (_) @to
  right: (_) @value) @update
(let_declaration
  pattern: (_) @to
  value: (_) @value) @let
(let_condition
  pattern: (_) @to
  value: (_) @value) @let

(reference_expression
  (mutable_specifier)
  value: (_) @value) @lend
(index_expression
  (_)
  .
  (_) @index)

; the collections of the standard library that change
(call_expression
  function: (field_expression
    value: (_) @to
    field: (field_identifier) @_does)
  (#any-of? @_does
    "insert" "remove" "push" "push_back" "push_front" "pop" "pop_back" "pop_front" "clear" "take"
    "replace" "retain" "drain" "extend" "append" "truncate" "swap" "swap_remove" "get_or_insert"
    "get_or_insert_with" "store" "fetch_add" "fetch_sub" "fetch_or" "fetch_and" "fetch_update"
    "compare_exchange" "compare_exchange_weak" "set")) @update

(call_expression
  function: (_) @function
  arguments: (_) @arguments) @call
(macro_invocation
  macro: (_) @function
  (token_tree) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  [
    (call_expression) @statement
    (await_expression (call_expression) @statement)
    (try_expression (call_expression) @statement)
    (try_expression (await_expression (call_expression) @statement))
  ])

(if_expression
  condition: (_) @condition)
(while_expression
  condition: (_) @condition)
(match_expression
  value: (_) @condition)
(match_arm
  pattern: (match_pattern
    condition: (_) @condition))

(return_expression (_) @return)
(closure_expression
  body: (_) @closure)

; `#[serde(rename = "outside")]` over a field
((attribute_item
  (attribute
    arguments: (token_tree
      (string_literal
        (string_content) @value)))) @outside
  .
  (field_declaration) )

; it only looks at what it is called on, or waits for it, or writes a line of a log
((call_expression
  function: (field_expression
    field: (field_identifier) @_does)) @looks
  (#any-of? @_does
    "len" "is_empty" "clone" "to_owned" "to_string" "to_vec" "as_ref" "as_str" "as_slice" "as_bytes"
    "as_deref" "is_some" "is_none" "is_ok" "is_err" "is_some_and" "is_none_or" "iter" "keys"
    "values" "get" "contains" "contains_key" "first" "last" "borrow" "deref" "unwrap" "expect"
    "unwrap_or" "unwrap_or_default" "unwrap_or_else" "map" "and_then" "cloned" "copied" "eq" "cmp"
    "load" "lock" "read" "write" "upgrade" "starts_with" "ends_with" "elapsed" "as_mut"
    "borrow_mut" "get_mut"))

(struct_expression
  name: (type_identifier) @_self
  (#eq? @_self "Self")) @make.self
(call_expression
  function: (identifier) @_self
  (#eq? @_self "Self")) @make.self
(function_item
  return_type: (_) @_type
  (#match? @_type "\\bSelf\\b")) @result.self

(string_literal) @text
(raw_string_literal) @text
