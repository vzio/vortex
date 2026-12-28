; What is done with types and values: see docs/reference/queries/lives.md.

; `const std = @import("std");`
((variable_declaration
  [
    (builtin_function (builtin_identifier) @_import)
    (field_expression object: (builtin_function (builtin_identifier) @_import))
  ]) @import
  (#eq? @_import "@import"))
(using_namespace_declaration) @import
(comment) @comment

; Types

(container_field
  name: (_) @name
  type: (_)? @type
  ("=" . (_) @value)?) @field

; (a declaration of a struct or an enum is no variable)
((variable_declaration
  ["const" "var"]
  .
  (identifier) @name
  type: (_)? @type
  "="
  .
  (_) @value) @variable
  (#not-match? @value "^((extern|packed) )?(struct|enum|union|opaque|error)\\b"))
(variable_declaration
  "var"
  .
  (identifier) @name
  type: (_) @type
  .
  ";") @variable

; it names what it takes, and keeps nothing
(function_signature) @signature

; `A{ … }`, `const a: A = .{ … }`, `allocator.create(A)`
(struct_initializer
  .
  (_) @type) @make
(variable_declaration
  type: (_) @type
  "="
  .
  (anonymous_struct_initializer)) @make
((call_expression
  function: (field_expression member: (identifier) @_does)
  arguments: (arguments . (identifier) @type .)) @make
  (#eq? @_does "create"))
((call_expression
  function: (field_expression member: (identifier) @_does)
  arguments: (arguments . (identifier) @type . (_) .)) @make
  (#eq? @_does "alloc"))
; `A.init()`
((call_expression
  function: (field_expression
    object: (_) @type
    member: (identifier) @name)) @make.through
  (#match? @type "(^|\\.)[A-Z][A-Za-z0-9]*(\\(.*\\))?$"))
; `fn init() A { return .{ … }; }`: what it gives back is made there
(function_declaration
  type: [
    (identifier) @type
    (error_union_type ok: (identifier) @type)
    (nullable_type (identifier) @type)
  ]
  body: (block
    (expression_statement
      (return_expression (anonymous_struct_initializer))))) @make

; `Self{ … }`, `@This(){ … }`, and `return .{ … }` of a function that gives one
((struct_initializer
  .
  (_) @_self) @make.self
  (#any-of? @_self "Self" "@This()"))
((function_declaration
  type: (_) @_type
  body: (block
    (expression_statement
      (return_expression (anonymous_struct_initializer) @make.self))))
  (#match? @_type "(\\bSelf\\b|@This\\(\\))"))
((function_declaration
  type: (_) @_type) @result.self
  (#match? @_type "(\\bSelf\\b|@This\\(\\))"))

(parameter
  name: (identifier) @name
  type: (_) @type) @parameter
(function_declaration
  type: (_) @type) @result

; Values

; `.name = value`
(initializer_list
  (assignment_expression
    left: (field_expression
      !object
      member: (identifier) @name)
    operator: "="
    right: (_) @value) @entry)

(assignment_expression
  left: [(identifier) (index_expression) (field_expression object: (_))] @to
  operator: "="
  right: (_) @value) @assign
(assignment_expression
  left: (dereference_expression) @to
  operator: "="
  right: (_) @value) @update
((assignment_expression
  left: (_) @to
  operator: _ @_operator
  right: (_) @value) @update
  (#not-eq? @_operator "="))
; (the grammar reads an assignment that is a statement as a declaration)
((variable_declaration
  .
  [(identifier) (index_expression) (field_expression)] @to
  "="
  .
  (_) @value) @assign
  (#not-match? @assign "^((pub|export|extern|threadlocal|comptime)\\s+)*(var|const)\\b"))
(variable_declaration
  .
  (dereference_expression) @to
  "="
  .
  (_) @value) @update
(variable_declaration
  .
  (_) @to
  [
    "+=" "-=" "*=" "/=" "%=" "|=" "&=" "^=" "<<=" ">>=" "+%=" "-%=" "*%=" "+|=" "-|=" "*|="
    "<<|="
  ]
  .
  (_) @value) @update
(variable_declaration
  ["const" "var"]
  .
  (identifier) @to
  "="
  .
  (_) @value) @let
; `|item|`
(for_statement
  .
  (_) @value
  (payload . (identifier) @to)) @let
(if_statement
  condition: (_) @value
  (payload . (identifier) @to)) @let
(while_statement
  condition: (_) @value
  (payload . (identifier) @to)) @let

(unary_expression
  operator: "&"
  argument: (_) @value) @lend
(index_expression
  index: (_) @index)

; the collections and the atomics of the standard library that change
((call_expression
  function: (field_expression
    object: (_) @to
    member: (identifier) @_does)) @update
  (#any-of? @_does
    "append" "appendSlice" "appendNTimes" "appendAssumeCapacity" "insert" "insertSlice" "put"
    "putNoClobber" "putAssumeCapacity" "remove" "swapRemove" "orderedRemove" "fetchRemove"
    "fetchSwapRemove" "fetchPut" "getOrPut" "pop" "popOrNull" "push" "resize" "shrinkAndFree"
    "shrinkRetainingCapacity" "clearRetainingCapacity" "clearAndFree" "store" "swap" "fetchAdd"
    "fetchSub" "cmpxchgStrong" "cmpxchgWeak"))
((builtin_function
  (builtin_identifier) @_does
  (arguments . (_) @to)) @update
  (#any-of? @_does "@memcpy" "@memset" "@atomicStore" "@atomicRmw"))

(call_expression
  function: (_) @function
  arguments: (_) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  [
    (call_expression) @statement
    (try_expression (call_expression) @statement)
    (catch_expression . (call_expression) @statement)
  ])
(for_statement
  body: (call_expression) @statement)
(while_statement
  body: (call_expression) @statement)
(if_statement
  body: (call_expression) @statement)

(if_statement
  condition: (_) @condition)
(if_expression
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(while_expression
  condition: (_) @condition)
(switch_expression
  .
  (_) @condition)
(switch_case
  (_) @condition
  "=>")

(return_expression (_) @return)

; it only looks at what it is called on, or waits for it, or writes a line of a log
((call_expression
  function: (field_expression
    member: (identifier) @_does)) @looks
  (#any-of? @_does
    "len" "count" "get" "contains" "keys" "values" "iterator" "load" "lock" "unlock" "lockShared"
    "unlockShared" "wait" "eql" "print" "debug" "info" "warn" "err"))

(string) @text
(multiline_string) @text
