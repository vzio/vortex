; What is done with types and values: see docs/reference/queries/lives.md.

; an element of a component makes one, and its attributes fill it
((jsx_self_closing_element
  name: (_) @type) @make
  (#match? @type "^[A-Z]"))
((jsx_opening_element
  name: (_) @type) @make
  (#match? @type "^[A-Z]"))
(jsx_attribute
  (property_identifier) @name
  (_) @value) @entry
