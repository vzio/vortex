//! Where the program starts, as each language's tags query says it (`@entry`).

use std::path::Path;

use vortex_codex::model::Symbol;
use vortex_codex::syntax::{sites, Sites};
use vortex_core::{syntax::Loader, Rope};
use vortex_lsp::OffsetEncoding;

fn loader() -> Loader {
    Loader::new(
        vortex_loader::config::default_lang_config()
            .try_into()
            .unwrap(),
    )
}

fn read(loader: &Loader, file: &str, text: &str) -> Sites {
    sites(
        loader,
        Path::new(file),
        &Rope::from(text),
        OffsetEncoding::Utf8,
    )
    .unwrap_or_else(|| panic!("{file}: no tags query"))
}

/// The names of the symbols marked as entry points, outermost first.
fn marked(symbols: &[Symbol], names: &mut Vec<String>) {
    for symbol in symbols {
        if symbol.entry {
            names.push(symbol.name.clone());
        }
        marked(&symbol.children, names);
    }
}

/// Each of `cases` is a file, its source and the symbols that are entry points.
fn check(cases: &[(&str, &str, &[&str])]) {
    let loader = loader();
    for &(file, text, expected) in cases {
        let found = read(&loader, file, text);
        let mut names = Vec::new();
        marked(&found.definitions, &mut names);
        assert_eq!(names, expected, "{file}: {text}");
        assert_eq!(
            found.entries.is_empty(),
            expected.is_empty(),
            "{file}: {text}"
        );
    }
}

/// Each of `cases` starts a program at a place that no symbol names.
fn check_file_only(cases: &[(&str, &str)]) {
    let loader = loader();
    for &(file, text) in cases {
        let found = read(&loader, file, text);
        let mut names = Vec::new();
        marked(&found.definitions, &mut names);
        assert!(names.is_empty(), "{file}: {text}: {names:?}");
        assert!(!found.entries.is_empty(), "{file}: {text}");
    }
}

#[test]
fn rust() {
    check(&[
        ("main.rs", "fn main() {}\nfn other() {}\n", &["main"]),
        ("main.rs", "#[tokio::main]\npub async fn main() {}\n", &["main"]),
        (
            "lib.rs",
            "struct S;\nimpl S {\n    fn main(&self) {}\n}\nmod m {\n    pub fn main() {}\n}\nfn a() {\n    fn main() {}\n}\n",
            &[],
        ),
        // code that is only quoted: in a macro's tokens and in a documentation example
        (
            "lib.rs",
            "fn a() {\n    quote! {\n        fn main() {}\n    };\n}\n\n/// ```\n/// fn main() {}\n/// ```\nfn b() {}\n",
            &[],
        ),
    ]);
}

#[test]
fn go() {
    check(&[
        (
            "main.go",
            "package main\n\nfunc helper() {}\n\n// Doc.\nfunc main() {}\n",
            &["main"],
        ),
        ("x.go", "package x\n\nfunc main() {}\n", &[]),
        (
            "x.go",
            "package main\n\ntype T struct{}\n\nfunc (t T) main() {}\n",
            &[],
        ),
        (
            "x.go",
            "package x\n\nfunc Serve(w http.ResponseWriter, r *http.Request) {}\n\nfunc Other(w http.ResponseWriter, _ *http.Request) {}\n",
            &["Serve", "Other"],
        ),
        (
            "x.go",
            "package x\n\nfunc serve(w http.ResponseWriter, r *http.Request) {}\nfunc Value(w http.ResponseWriter, r http.Request) {}\nfunc More(w http.ResponseWriter, r *http.Request, n int) {}\nfunc Two(a, b http.ResponseWriter, r *http.Request) {}\nfunc Result(w http.ResponseWriter, r *http.Request) error { return nil }\n\nfunc (t T) ServeHTTP(w http.ResponseWriter, r *http.Request) {}\n",
            &[],
        ),
    ]);
}

#[test]
fn c_and_cpp() {
    check(&[
        ("main.c", "int main(void) { return 0; }\n", &["main"]),
        (
            "main.c",
            "#ifdef _WIN32\nint wmain(void) { return 0; }\n#else\nint main(void) { return 0; }\n#endif\n",
            &["wmain", "main"],
        ),
        (
            "win.c",
            "int WINAPI WinMain(HINSTANCE a, HINSTANCE b, LPSTR c, int d) { return 0; }\nint APIENTRY wWinMain(HINSTANCE a, HINSTANCE b, LPWSTR c, int d) { return 0; }\n",
            &["WinMain", "wWinMain"],
        ),
        ("main.h", "int main(void);\n", &[]),
        ("x.c", "int run(void) { return main(); }\n", &[]),
        ("main.cpp", "int main(int argc, char **argv) { return 0; }\n", &["main"]),
        (
            "x.cpp",
            "class A {\n    int main() { return 0; }\n};\nint A::main() { return 0; }\nnamespace n {\nint main() { return 0; }\n}\nint main();\n",
            &[],
        ),
    ]);
}

#[test]
fn javascript_and_typescript() {
    for extension in ["js", "jsx", "ts", "tsx"] {
        let loader = loader();
        let file = format!("x.{extension}");
        // TypeScript's query has no definition for a function that is assigned: only a
        // server has a symbol for it, matched by the position of the name
        let script = extension.starts_with('j');
        let constant: &[&str] = if script { &["handler"] } else { &[] };
        let routes: &[&str] = if script {
            &["GET", "POST", "PUT"]
        } else {
            &["GET", "PUT"]
        };
        let cases: [(&str, &[&str]); 8] = [
            ("export function handler(event) {}\n", &["handler"]),
            ("export default async function handler(q, s) {}\n", &["handler"]),
            (
                "export async function GET() {}\nexport const POST = async () => {};\nexport function PUT() {}\n",
                routes,
            ),
            ("exports.handler = async (event) => {};\n", constant),
            ("module.exports.handler = function () {};\n", constant),
            (
                "function handler() {}\nconst GET = () => {};\nexport function get() {}\nexport function handlers() {}\nother.handler = () => {};\n",
                &[],
            ),
            (
                "function f() {\n  exports.handler = () => {};\n  createRoot(el).render(x);\n  const root = ReactDOM.createRoot(el);\n}\n",
                &[],
            ),
            (
                "export const DELETE = 'delete';\nconst o = { main() {} };\nfoo.render(x);\n",
                &[],
            ),
        ];
        for (text, expected) in cases {
            let found = read(&loader, &file, text);
            let mut names = Vec::new();
            marked(&found.definitions, &mut names);
            // TSX's query defines no functions of its own: a server's symbols are marked
            let expected: &[&str] = if extension == "tsx" { &[] } else { expected };
            assert_eq!(names, expected, "{file}: {text}");
        }
        // the last three have no entry point at all
        for (text, _) in &cases[cases.len() - 3..] {
            let found = read(&loader, &file, text);
            assert!(found.entries.is_empty(), "{file}: {text}");
        }
        let text = "export const handler = async () => {};\n";
        let mut names = Vec::new();
        let found = read(&loader, &file, text);
        marked(&found.definitions, &mut names);
        assert_eq!(names, constant, "{file}");
        // the name's position, where a server's symbol is matched
        assert!(found.entries.contains(&(0, 13)), "{file}");
        let found = read(&loader, &file, "export function handler() {}\n");
        assert!(found.entries.contains(&(0, 16)), "{file}");
        for text in [
            "#!/usr/bin/env node\nrun();\n",
            "createRoot(document.getElementById('root')).render(app);\n",
            "const root = createRoot(el);\nroot.render(app);\n",
            "hydrateRoot(el, app);\n",
            "ReactDOM.createRoot(el).render(app);\n",
            "const root = ReactDOM.createRoot(el);\n",
            "ReactDOM.render(app, el);\n",
            "exports.handler = wrap(run);\n",
            "exports.handler = async (event) => {};\n",
            "module.exports.handler = function () {};\n",
        ] {
            let found = read(&loader, &file, text);
            assert!(!found.entries.is_empty(), "{file}: {text}");
        }
    }
    check_file_only(&[
        (
            "x.tsx",
            "createRoot(document.getElementById('root')!).render(<App />);\n",
        ),
        ("x.ts", "#!/usr/bin/env node\nfunction main() {}\nmain();\n"),
    ]);
}

#[test]
fn code_blocks_of_a_markdown_file_start_nothing() {
    let loader = loader();
    let text = "# A\n\n```rust\nfn main() {}\n```\n\n```sh\n#!/bin/sh\n```\n";
    assert!(read(&loader, "README.md", text).entries.is_empty());
}

#[test]
fn a_main_among_many_functions_is_found() {
    let many = |line: &str| {
        (0..2000)
            .map(|i| line.replace('#', &i.to_string()))
            .collect::<String>()
    };
    check(&[
        (
            "main.go",
            &format!("package main\n{}func main() {{}}\n", many("func f#() {}\n")),
            &["main"],
        ),
        (
            "main.c",
            &format!("{}int main(void) {{}}\n", many("void f#(void) {}\n")),
            &["main"],
        ),
    ]);
}

#[test]
fn lua() {
    check(&[
        (
            "main.lua",
            "function love.load() end\nfunction love.run() end\nfunction love.draw() end\n",
            &["load", "run"],
        ),
        (
            "x.lua",
            "function M.load() end\nfunction load() end\nfunction love:load() end\nlocal function main() end\n",
            &[],
        ),
    ]);
    check_file_only(&[("x.lua", "#!/usr/bin/env lua\nprint(1)\n")]);
}

#[test]
fn python() {
    check_file_only(&[
        (
            "x.py",
            "def main():\n    pass\n\nif __name__ == \"__main__\":\n    main()\n",
        ),
        ("x.py", "if '__main__' == __name__:\n    pass\n"),
    ]);
    check(&[
        ("x.py", "def main():\n    pass\n", &[]),
        ("x.py", "if __name__ != \"__main__\":\n    pass\n", &[]),
        (
            "x.py",
            "def f():\n    if __name__ == \"__main__\":\n        pass\n",
            &[],
        ),
    ]);
}

#[test]
fn java() {
    check(&[
        (
            "A.java",
            "public class A {\n    public static void main(String[] args) {}\n}\n",
            &["main"],
        ),
        (
            "A.java",
            "class A {\n    static public void main(String... args) {}\n}\n",
            &["main"],
        ),
        (
            "A.java",
            "class A {\n    public static void main(final String args[]) {}\n}\n",
            &["main"],
        ),
        (
            "A.java",
            "class A {\n    public void main(String[] args) {}\n    static void main(String... args) {}\n    public static int main(String[] a) { return 0; }\n    public static void main(int[] a) {}\n    public static void main(String a) {}\n    public static void main() {}\n    public static void run(String[] a) {}\n}\n",
            &[],
        ),
    ]);
}
