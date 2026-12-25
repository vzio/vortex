//! What the tags queries count: the decisions of each function (`@branches`, `@branch`).

use std::path::Path;

use vortex_codex::model::Symbol;
use vortex_codex::syntax::{sites, Sites};
use vortex_core::{syntax::Loader, Rope};
use vortex_lsp::OffsetEncoding;

fn read(file: &str, text: &str) -> Sites {
    let loader = Loader::new(
        vortex_loader::config::default_lang_config()
            .try_into()
            .unwrap(),
    );
    sites(
        &loader,
        Path::new(file),
        &Rope::from(text),
        OffsetEncoding::Utf8,
    )
    .unwrap_or_else(|| panic!("{file}: no tags query"))
}

fn find<'a>(symbols: &'a [Symbol], name: &str) -> Option<&'a Symbol> {
    symbols.iter().find_map(|symbol| {
        (symbol.name == name)
            .then_some(symbol)
            .or_else(|| find(&symbol.children, name))
    })
}

/// The position of the first whole word `name` in `text`: where its definition names it.
fn name_at(text: &str, name: &str) -> (u32, u32) {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    for (line, content) in text.lines().enumerate() {
        for (column, _) in content.match_indices(name) {
            if !word(content[..column].chars().next_back())
                && !word(content[column + name.len()..].chars().next())
            {
                return (line as u32, column as u32);
            }
        }
    }
    panic!("{name} is not in the text");
}

/// Checks the count of each of `expected`, by its name's position, and that the definition with
/// that name, if the query has one, says the same. `listed` are those that must be definitions.
fn check(file: &str, text: &str, expected: &[(&str, u32)], listed: &[&str]) {
    let sites = read(file, text);
    for &(name, count) in expected {
        let at = name_at(text, name);
        assert_eq!(
            sites.branches.get(&at),
            Some(&count),
            "{file}: {name} at {at:?}: {:?}",
            sites.branches
        );
    }
    assert_eq!(
        sites.branches.len(),
        expected.len(),
        "{file}: {:?}",
        sites.branches
    );
    for &name in listed {
        let count = expected.iter().find(|(n, _)| *n == name).unwrap().1;
        let symbol = find(&sites.definitions, name)
            .unwrap_or_else(|| panic!("{file}: no definition {name}: {:?}", sites.definitions));
        assert_eq!(symbol.branches, Some(count), "{file}: {name}");
    }
}

#[test]
fn rust() {
    let text = r#"
trait T {
    fn signature(&self);
}

fn straight() -> Option<u8> {
    let a = read()?;
    loop {
        break;
    }
    Some(a)
}

fn every(x: Option<u8>, items: &[u8]) {
    if x.is_some() && !items.is_empty() {
    } else if items.len() > 1 || x.is_none() {
    } else {
    }
    while ready() {}
    for item in items {}
    if let Some(a) = x && a > 1 {}
    let Some(y) = x else { return };
    match y {
        0 => {}
        1 | 2 => {}
        n if n > 3 => {}
        _ if ready() => {}
        _ => {}
    }
}

struct S;
impl S {
    fn method(&self) {
        if true {}
    }
}

fn closing(items: &[u8]) {
    let odd = items.iter().filter(|i| if **i > 1 { true } else { false });
}

fn outer() {
    fn inner() {
        if a {}
        if b {}
    }
    while c {}
}
"#;
    // every: if, &&, else if, ||, while, for, if let, && (chain), let else,
    // arms 0, 1 | 2, n, the guard of n, the guard of _
    check(
        "x.rs",
        text,
        &[
            ("straight", 0),
            ("every", 14),
            ("method", 1),
            ("closing", 1),
            ("outer", 1),
            ("inner", 2),
        ],
        &["straight", "every", "method", "closing", "outer", "inner"],
    );
}

const SCRIPT: &str = r#"
function straight(a) {
  for (;;) { break; }
  return a?.b;
}

function every(a, b) {
  if (a && b) {
  } else if (a || b) {
  } else {
  }
  for (let i = 0; i < 1; i++) {}
  for (const x of a) {}
  for (const k in a) {}
  while (a) {}
  do {} while (b);
  switch (a) {
    case 1:
    case 2:
      break;
    default:
      break;
  }
  try {} catch (e) {}
  return a ? b ?? 1 : 2;
}

class C {
  method() {
    if (this) {}
  }
}

function closing(items) {
  return items.filter((i) => (i ? 1 : 0));
}

const arrow = (a) => (a ? 1 : 0);

function outer() {
  function inner() {
    if (a) {}
    if (b) {}
  }
  while (c) {}
}
"#;

#[test]
fn javascript_and_typescript() {
    // every: if, &&, else if, ||, for, for of, for in, while, do, case, case, catch, ?, ??
    let expected = [
        ("straight", 0),
        ("every", 14),
        ("method", 1),
        ("closing", 1),
        ("arrow", 1),
        ("outer", 1),
        ("inner", 2),
    ];
    for file in ["x.js", "x.jsx"] {
        let all = expected.map(|(name, _)| name);
        check(file, SCRIPT, &expected, &all);
    }
    // TypeScript's query has no definition for a function assigned to a constant, and TSX's
    // has none for functions at all: a server names them.
    let listed = ["straight", "every", "method", "closing", "outer", "inner"];
    check("x.ts", SCRIPT, &expected, &listed);
    check("x.tsx", SCRIPT, &expected, &[]);
}

#[test]
fn typescript_signatures_and_jsx() {
    let text = "declare function signature(a: string): void;\ninterface I { method(): void }\n\
                type T<A> = A extends string ? 1 : 2;\n";
    check("x.ts", text, &[], &[]);
    let text = "const view = (a) => <p>{a && <b/>}{a ? 1 : 2}</p>;\n";
    for file in ["x.jsx", "x.tsx"] {
        check(file, text, &[("view", 2)], &[]);
    }
}

#[test]
fn go() {
    let text = r#"package x

func external()

func straight() {
	for {
		break
	}
}

func every(a, b bool, c chan int, v any) {
	if a && b {
	} else if a || b {
	} else {
	}
	for a {
	}
	for i := 0; i < 1; i++ {
	}
	for range c {
	}
	switch {
	case a:
	case b:
	default:
	}
	switch v.(type) {
	case int:
	default:
	}
	select {
	case <-c:
	default:
	}
}

func (s S) method() {
	if true {
	}
}

func closing() {
	go func() {
		if true {
		}
	}()
}
"#;
    // every: if, &&, else if, ||, for x 3, case x 2, type case, select case
    check(
        "x.go",
        text,
        &[
            ("straight", 0),
            ("every", 11),
            ("method", 1),
            ("closing", 1),
        ],
        &["straight", "every", "method", "closing"],
    );
}

const C: &str = r#"
int declared(int a);

int straight(void) {
    for (;;) { break; }
    return 0;
}

int every(int a, int b) {
    if (a && b) {
    } else if (a || b) {
    } else {
    }
    for (int i = 0; i < a; i++) {}
    while (a) {}
    do {} while (b);
    switch (a) {
    case 1:
    case 2:
        break;
    default:
        break;
    }
    return a ? b : 0;
}

char *pointer(int a) { if (a) {} return 0; }

char **twice(int a) { if (a) {} return 0; }
"#;

// every: if, &&, else if, ||, for, while, do, case, case, ?
const C_EXPECTED: [(&str, u32); 4] = [("straight", 0), ("every", 10), ("pointer", 1), ("twice", 1)];

#[test]
fn c() {
    let names = C_EXPECTED.map(|(name, _)| name);
    check("x.c", C, &C_EXPECTED, &names);
}

#[test]
fn cpp() {
    let names = C_EXPECTED.map(|(name, _)| name);
    check("x.cpp", C, &C_EXPECTED, &names);
    let text = r#"
struct S {
    S() { if (a) {} }
    void method(int a) { if (a) {} }
    void deleted() = delete;
};

void S::outside() { while (a) {} }

void N::S::nested() { if (a) {} }

int &reference(int &a) { if (a) {} return a; }

void every(std::vector<int> v, bool a, bool b) {
    for (int x : v) {}
    if (a and b or a) {}
    try {} catch (...) {}
    auto f = [](int x) { return x ? 1 : 0; };
}
"#;
    // every: for, if, and, or, catch, the closure's ?
    check(
        "x.cpp",
        text,
        &[
            // the constructor, not the struct
            ("S() {", 1),
            ("method", 1),
            ("outside", 1),
            ("nested", 1),
            ("reference", 1),
            ("every", 6),
        ],
        // the query has no definition for a name with two qualifiers
        &["method", "outside", "every"],
    );
}

#[test]
fn lua() {
    let text = r#"
local function straight()
end

function every(a, b)
  if a and b then
  elseif a or b then
  else
  end
  while a do end
  repeat until b
  for i = 1, 2 do end
  for k in pairs(a) do end
end

function M:method()
  if true then end
end

M.assigned = function(a)
  if a then end
end

local function closing(t)
  table.sort(t, function(x, y) if x then return y end end)
end

local function outer()
  local function inner()
    if a then end
    if b then end
  end
  while c do end
end
"#;
    // every: if, and, elseif, or, while, repeat, for, for
    let expected = [
        ("straight", 0),
        ("every", 8),
        ("method", 1),
        ("assigned", 1),
        ("closing", 1),
        ("outer", 1),
        ("inner", 2),
    ];
    let names = expected.map(|(name, _)| name);
    check("x.lua", text, &expected, &names);
}

#[test]
fn python() {
    let text = r#"
def straight():
    f = lambda: 0
    return f

def every(a, b, v):
    if a and b:
        pass
    elif a or b:
        pass
    else:
        pass
    for x in v:
        pass
    while a:
        pass
    y = [x for x in v if x]
    z = 1 if a else 2
    try:
        pass
    except ValueError:
        pass
    match v:
        case 1:
            pass
        case 2 | 3:
            pass
        case n if n > 4:
            pass
        case _ if a:
            pass
        case _:
            pass

class C:
    def method(self):
        if self:
            pass

def closing(v):
    return sorted(v, key=lambda x: x if x else 0)

def outer():
    def inner():
        if a:
            pass
        if b:
            pass
    while c:
        pass
"#;
    // every: if, and, elif, or, for, while, comprehension for and if, conditional, except,
    // cases 1, 2 | 3, n, the guards of n and _
    check(
        "x.py",
        text,
        &[
            ("straight", 0),
            ("every", 15),
            ("method", 1),
            ("closing", 1),
            ("outer", 1),
            ("inner", 2),
        ],
        &["straight", "every", "method", "closing", "outer", "inner"],
    );
}

#[test]
fn java() {
    let text = r#"
interface I {
    void declared();
}

class C {
    void straight() {
        for (;;) { break; }
    }

    void every(boolean a, boolean b, int[] v, Object o) {
        if (a && b) {
        } else if (a || b) {
        } else {
        }
        for (int i = 0; i < 1; i++) {}
        for (int x : v) {}
        while (a) {}
        do {} while (b);
        switch (v[0]) {
            case 1:
            case 2:
                break;
            default:
                break;
        }
        switch (o) {
            case String s when a -> {}
            default -> {}
        }
        try {} catch (Exception e) {}
        int y = a ? 1 : 2;
    }

    C(int a) {
        if (a > 0) {}
    }

    void closing() {
        run(() -> { if (true) {} });
    }

    void outer() {
        new Object() {
            void inner() {
                if (a) {}
                if (b) {}
            }
        };
        while (c) {}
    }
}
"#;
    // every: if, &&, else if, ||, for, for, while, do, case, case, case, when, catch, ?
    check(
        "x.java",
        text,
        &[
            ("straight", 0),
            ("every", 14),
            // the constructor, not the class
            ("C(int a)", 1),
            ("closing", 1),
            ("outer", 1),
            ("inner", 2),
        ],
        &["straight", "every", "closing", "outer", "inner"],
    );
}

#[test]
fn every_function_of_a_real_file_is_counted() {
    let text = include_str!("../src/scan.rs");
    let sites = read("scan.rs", text);
    let mut counted = 0;
    let mut symbols: Vec<&Symbol> = sites.definitions.iter().collect();
    while let Some(symbol) = symbols.pop() {
        symbols.extend(&symbol.children);
        let line = text.lines().nth(symbol.name_at.0 as usize).unwrap();
        if line.contains(&format!("fn {}", symbol.name)) {
            assert!(symbol.branches.is_some(), "{}: {line}", symbol.name);
            counted += 1;
        }
    }
    assert!(counted > 5, "{counted}");
}
