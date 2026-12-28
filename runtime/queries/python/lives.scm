; What is done with types and values: see docs/reference/queries/lives.md.

(import_statement) @import
(import_from_statement) @import
(future_import_statement) @import
; it only says which names are meant
(global_statement) @import
(nonlocal_statement) @import
(comment) @comment
; only the letters: what an f-string puts in braces is code
(string_content) @text

; Types

; declared in the body of the class, a form of an enum among them
((class_definition
  body: (block
    (expression_statement
      (assignment
        left: (identifier) @name
        type: (_)? @type
        right: (_)? @value) @field)))
  (#not-match? @name "^__.*__$"))

; set by the function that fills a new one, also in a branch of it
((function_definition
  name: (identifier) @_init
  body: (block
    [
      (expression_statement
        (assignment
          left: (attribute object: (identifier) @_self attribute: (identifier) @name)
          type: (_)? @type
          right: (_) @value) @field)
      (_
        (block
          (expression_statement
            (assignment
              left: (attribute object: (identifier) @_self attribute: (identifier) @name)
              type: (_)? @type
              right: (_) @value) @field)))
      (if_statement
        alternative: (_
          (block
            (expression_statement
              (assignment
                left: (attribute object: (identifier) @_self attribute: (identifier) @name)
                type: (_)? @type
                right: (_) @value) @field))))
    ]))
  (#any-of? @_init "__init__" "__post_init__")
  (#eq? @_self "self"))

; `self.transport = transport`: the annotation of the parameter is the type of the field
((function_definition
  name: (identifier) @_init
  parameters: (parameters
    [
      (typed_parameter (identifier) @_parameter type: (_) @type @field)
      (typed_default_parameter name: (identifier) @_parameter type: (_) @type @field)
    ])
  body: (block
    (expression_statement
      (assignment
        left: (attribute object: (identifier) @_self attribute: (identifier) @name)
        right: (identifier) @_value))))
  (#eq? @_init "__init__")
  (#eq? @_self "self")
  (#eq? @_parameter @_value))

((function_definition
  name: (identifier) @_init) @constructor
  (#any-of? @_init "__init__" "__new__" "__post_init__"))

(module
  (expression_statement
    (assignment
      left: (identifier) @name
      type: (_)? @type
      right: (_)? @value) @variable))

; it names what it takes, and keeps nothing
((generic_type
  (identifier) @_callable) @signature
  (#eq? @_callable "Callable"))

((call
  function: (identifier) @type) @make
  (#match? @type "^_*[A-Z]"))
((call
  function: (attribute
    attribute: (identifier) @_name) @type) @make
  (#match? @_name "^_*[A-Z]"))
((call
  function: (attribute
    object: [(identifier) (attribute)] @type
    attribute: (identifier) @name)) @make.through
  (#match? @type "(^|\\.)_*[A-Z]\\w*$")
  (#not-match? @name "^_*[A-Z]"))

((call
  function: (identifier) @_cls) @make.self
  (#eq? @_cls "cls"))
((function_definition
  return_type: (type (identifier) @_self)) @result.self
  (#eq? @_self "Self"))

(class_definition
  superclasses: (argument_list
    [(identifier) (attribute) (subscript)] @type @kind))

(typed_parameter
  (identifier) @name
  type: (_) @type) @parameter
(typed_parameter
  [(list_splat_pattern (identifier) @name) (dictionary_splat_pattern (identifier) @name)]
  type: (_) @type) @parameter
(typed_default_parameter
  name: (identifier) @name
  type: (_) @type) @parameter
(function_definition
  return_type: (_) @type) @result

((function_definition
  name: (identifier) @name) @end
  (#eq? @name "__del__"))

; Values

; a keyword to what is made, as to a dataclass
((call
  function: (identifier) @_type
  arguments: (argument_list
    (keyword_argument
      name: (identifier) @name
      value: (_) @value) @entry))
  (#match? @_type "^(_*[A-Z]|cls$)"))

(assignment
  left: (_) @to
  right: (_) @value) @assign
(assignment
  left: [(pattern_list (_) @to) (tuple_pattern (_) @to)]
  right: (_) @value) @assign
(augmented_assignment
  left: (_) @to
  right: (_) @value) @update
(delete_statement
  [(expression_list (_) @to) (attribute) @to (subscript) @to]) @update

; a name gets a value: what is made there may go on under that name
(assignment
  left: (identifier) @to
  right: (_) @value) @let
(named_expression
  name: (identifier) @to
  value: (_) @value) @let
(for_statement
  left: (_) @to
  right: (_) @value) @let
(for_in_clause
  left: (_) @to
  right: (_) @value) @let
(as_pattern
  . (_) @value
  alias: (as_pattern_target) @to) @let

(subscript
  subscript: (_) @index)

; the collections of the standard library that change
(call
  function: (attribute
    object: (_) @to
    attribute: (identifier) @_does)
  (#any-of? @_does
    "append" "appendleft" "extend" "extendleft" "insert" "remove" "pop" "popleft" "popitem" "clear"
    "sort" "reverse" "rotate" "update" "setdefault" "add" "discard" "difference_update"
    "intersection_update" "symmetric_difference_update" "subtract" "put" "put_nowait" "set")) @update
(call
  function: (attribute
    object: (identifier) @_module
    attribute: (identifier) @_does)
  arguments: (argument_list . (_) @to)
  (#any-of? @_module "heapq" "bisect")
  (#any-of? @_does
    "heappush" "heappop" "heapify" "heapreplace" "heappushpop" "insort" "insort_left"
    "insort_right")) @update
(call
  function: (identifier) @_does
  arguments: (argument_list . (_) @to)
  (#any-of? @_does "setattr" "delattr")) @update

(call
  function: (_) @function
  arguments: (_) @arguments) @call

; made for what it does, for nobody takes what it gives back
(expression_statement
  [
    (call) @statement
    (await (call) @statement)
  ])

(if_statement
  condition: (_) @condition)
(elif_clause
  condition: (_) @condition)
(while_statement
  condition: (_) @condition)
(conditional_expression
  . (_)
  . (_) @condition)
(if_clause
  (_) @condition)
(match_statement
  subject: (_) @condition)

(return_statement
  (_) @return)
(lambda
  body: (_) @closure)

; it only looks at what it is called on, or waits for it, or writes a line of a log
((call
  function: (attribute
    attribute: (identifier) @_does)) @looks
  (#any-of? @_does
    "get" "keys" "values" "items" "copy" "index" "count" "find" "startswith" "endswith" "join" "split"
    "format" "encode" "decode" "lower" "upper" "strip" "isdigit" "union" "intersection" "difference"
    "issubset" "issuperset" "isdisjoint" "empty" "full" "qsize" "is_set" "locked" "acquire" "release"
    "wait" "done" "result" "debug" "info" "warning" "error" "exception" "critical" "log"))
