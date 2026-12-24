; What Codex reads alike in JavaScript and TypeScript.

; `@entry`: where the program starts, in JavaScript and TypeScript.

; a `#!` line
(program
  (hash_bang_line) @entry)

; serverless handlers and route handlers: `export function handler`, `export const GET = ...`
(program
  (export_statement
    declaration: [
      (function_declaration
        name: (identifier) @entry)
      (lexical_declaration
        (variable_declarator
          name: (identifier) @entry
          value: [
            (arrow_function)
            (function_expression)
            (call_expression)
            (identifier)
            (member_expression)
          ]))
    ])
  (#any-of? @entry "handler" "GET" "POST" "PUT" "PATCH" "DELETE" "HEAD" "OPTIONS"))

; `exports.handler = ...`
(program
  (expression_statement
    (assignment_expression
      left: (member_expression
        object: (identifier) @_exports
        property: (property_identifier) @entry)))
  (#eq? @_exports "exports")
  (#eq? @entry "handler"))

; `module.exports.handler = ...`
(program
  (expression_statement
    (assignment_expression
      left: (member_expression
        object: (member_expression) @_exports
        property: (property_identifier) @entry)))
  (#eq? @_exports "module.exports")
  (#eq? @entry "handler"))

; a page mounted by a statement of the program: `createRoot(el).render(...)`,
; `const root = createRoot(el)`, `hydrateRoot(el, ...)`
(program
  [
    (expression_statement
      (call_expression
        function: (identifier) @entry))
    (expression_statement
      (call_expression
        function: (member_expression
          object: (call_expression
            function: (identifier) @entry)
          property: (property_identifier) @_render)))
    (lexical_declaration
      (variable_declarator
        value: (call_expression
          function: (identifier) @entry)))
    (variable_declaration
      (variable_declarator
        value: (call_expression
          function: (identifier) @entry)))
  ]
  (#any-of? @entry "createRoot" "hydrateRoot"))

; the same through `ReactDOM`, and its older `ReactDOM.render` and `ReactDOM.hydrate`
(program
  [
    (expression_statement
      (call_expression
        function: (member_expression
          object: (identifier) @_dom
          property: (property_identifier) @entry)))
    (expression_statement
      (call_expression
        function: (member_expression
          object: (call_expression
            function: (member_expression
              object: (identifier) @_dom
              property: (property_identifier) @entry))
          property: (property_identifier) @_render)))
    (lexical_declaration
      (variable_declarator
        value: (call_expression
          function: (member_expression
            object: (identifier) @_dom
            property: (property_identifier) @entry))))
    (variable_declaration
      (variable_declarator
        value: (call_expression
          function: (member_expression
            object: (identifier) @_dom
            property: (property_identifier) @entry))))
  ]
  (#eq? @_dom "ReactDOM")
  (#any-of? @entry "createRoot" "hydrateRoot" "render" "hydrate"))

; A capture that starts with `_` is only for a predicate.
