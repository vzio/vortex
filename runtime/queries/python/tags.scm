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

; The API browser (this fork): names without a leading underscore are public; dunder methods
; (`__init__`) count as public.
(class_definition
  name: (identifier) @public
  (#match? @public "^([^_]|__.*__$)"))

(function_definition
  name: (identifier) @public
  (#match? @public "^([^_]|__.*__$)"))

(module
  (expression_statement
    (assignment
      left: (identifier) @public
      (#match? @public "^([^_]|__.*__$)"))))
