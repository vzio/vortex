//! What each language's tags query says is a test (`@test`): the names it marks and the lines it
//! covers.

// a list of one range of lines is meant as that
#![allow(clippy::single_range_in_vec_init)]

use std::collections::BTreeSet;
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

/// The text at the positions of the tests' names, in the order of the file.
fn names(sites: &Sites, text: &str) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut at: Vec<_> = sites.test_names.iter().copied().collect();
    at.sort_unstable();
    at.into_iter()
        .map(|(line, column)| {
            lines[line as usize][column as usize..]
                .split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ' '))
                .next()
                .unwrap()
                .trim_end()
                .to_string()
        })
        .collect()
}

/// The lines the tests cover, counted from 1.
fn lines(sites: &Sites) -> BTreeSet<u32> {
    sites
        .tests
        .iter()
        .flat_map(|span| {
            // a span that ends at the start of a line doesn't cover it
            let last = span.end.0 - u32::from(span.end.1 == 0 && span.end.0 > span.start.0);
            span.start.0 + 1..=last + 1
        })
        .collect()
}

#[track_caller]
fn check(file: &str, text: &str, expected: &[&str], covered: &[std::ops::RangeInclusive<u32>]) {
    let sites = read(file, text);
    assert_eq!(names(&sites, text), expected, "{file}: names");
    let covered: BTreeSet<u32> = covered.iter().cloned().flatten().collect();
    assert_eq!(lines(&sites), covered, "{file}: lines");
}

/// Whether the definition `name` says it is a test.
fn marked(symbols: &[Symbol], name: &str) -> Option<bool> {
    symbols.iter().find_map(|symbol| {
        if symbol.name == name {
            Some(symbol.test)
        } else {
            marked(&symbol.children, name)
        }
    })
}

#[test]
fn rust_test_functions() {
    let text = r#"fn code() {}

/// Says what it checks.
#[test]
fn plain() {}

#[tokio::test(flavor = "multi_thread")]
async fn on_tokio() {}

#[ignore = "slow"]
// why
#[tokio::test]
/// after
#[should_panic]
fn surrounded() {
    code();
}

#[rstest]
#[case(1)]
fn cases(#[case] n: u32) {}

#[test_case(1; "one")]
#[test_case(2; "two")]
fn each() {}

#[bench]
fn speed(b: &mut Bencher) {}

/// Not a test.
#[inline]
#[cfg_attr(test, derive(Debug))]
#[testing]
fn documented() {}

struct S {
    #[serde(default)]
    test: u32,
}

impl S {
    #[test]
    fn in_an_impl() {}
}
"#;
    check(
        "x.rs",
        text,
        &[
            "plain",
            "on_tokio",
            "surrounded",
            "cases",
            "each",
            "speed",
            "in_an_impl",
        ],
        &[4..=5, 7..=8, 10..=17, 19..=21, 23..=25, 27..=28, 42..=43],
    );
    let found = read("x.rs", text);
    assert_eq!(marked(&found.definitions, "plain"), Some(true));
    assert_eq!(marked(&found.definitions, "code"), Some(false));
}

#[test]
fn rust_what_is_compiled_only_for_tests() {
    let text = r#"#[cfg(test)]
mod tests;

#[cfg(all(unix, test))]
mod on_unix {
    fn helper() {}
}

#[cfg(all(any(unix, windows), test))]
use std::fs;

#[cfg(test)]
impl S {}

#[cfg(test)]
pub(crate) fn fixture() {}

#[cfg(not(test))]
fn real() {}

#[cfg(any(test, feature = "testing"))]
mod shared {}

#[cfg(all(not(test), unix))]
fn also_real() {}

#[cfg(all(any(test, unix), windows))]
fn real_too() {}

#[cfg(feature = "test")]
fn a_feature() {}

mod plain;
"#;
    check(
        "x.rs",
        text,
        &["tests", "on_unix", "fixture"],
        &[1..=2, 4..=7, 9..=10, 12..=13, 15..=16],
    );
    check("x.rs", "#![cfg(test)]\n\nfn helper() {}\n", &[], &[1..=3]);
}

#[test]
fn a_long_run_of_comments_and_attributes() {
    // the doc comment before the first attribute is not counted
    let mut text = "/// line\n".repeat(400);
    text.push_str("#[test]\n");
    text.push_str(&"// why\n".repeat(400));
    text.push_str("fn long() {}\n");
    check("x.rs", &text, &["long"], &[401..=802]);

    let mut text = "#[test_case(1)]\n".repeat(400);
    text.push_str("fn many() {}\n");
    assert_eq!(names(&read("x.rs", &text), &text), ["many"]);
}

#[test]
fn go() {
    let text = r#"package x

func TestAdd(t *testing.T) {
}

func BenchmarkAdd(b *testing.B) {}

func FuzzAdd(f *testing.F) {}

func ExampleAdd() {}

func TestMain(m *testing.M) {}

func Testimony(t *testing.T) {}

func TestData() []int { return nil }

func TestServer(addr string) {}

func Examples(n int) {}

func helper(t *testing.T) {}

func (s *Suite) TestMethod() {}
"#;
    check(
        "x_test.go",
        text,
        &[
            "TestAdd",
            "BenchmarkAdd",
            "FuzzAdd",
            "ExampleAdd",
            "TestMain",
        ],
        &[3..=4, 6..=6, 8..=8, 10..=10, 12..=12],
    );
}

#[test]
fn python() {
    let text = r#"def testament():
    pass

@pytest.mark.parametrize("n", [1])
def test_add(n):
    pass

class TestThing:
    def test_one(self):
        pass

class Arithmetic(unittest.TestCase):
    def setUp(self):
        pass

@skip
class Other(TestCase):
    pass

class Real(Base):
    def run_test(self):
        pass
"#;
    check(
        "x.py",
        text,
        &["test_add", "TestThing", "test_one", "Arithmetic", "Other"],
        &[4..=6, 8..=10, 12..=14, 16..=18],
    );
}

#[test]
fn javascript_and_typescript() {
    let text = r#"import { add } from "./add";

describe("add", () => {
  it("adds", () => {});
});

test.only("one", async () => {});

it.each([[1, 2]])("adds %i", (a, b) => {});

describe.skip.each`
  a
`("table", () => {});

test.describe.only("nested", () => {});

suite(add, function () {});

test(value);
const x = it("not a statement");
test.beforeEach(() => {});
model.it("a method", () => {});
/a/.test("b");
it(a, b);
"#;
    for file in ["x.js", "x.jsx", "x.ts", "x.tsx"] {
        check(
            file,
            text,
            &[],
            &[3..=5, 7..=7, 9..=9, 11..=13, 15..=15, 17..=17],
        );
        // one match a call: the patterns of a language are not inherited twice
        assert_eq!(read(file, text).tests.len(), 7, "{file}");
    }
}

#[test]
fn java() {
    let text = r#"class AddTest {
    @Test
    void adds() {}

    @DisplayName("many")
    @org.junit.jupiter.params.ParameterizedTest(name = "{0}")
    void many(int n) {}

    @RepeatedTest(3)
    public void again() {}

    @BeforeEach
    void setUp() {}

    @Override
    public String toString() { return ""; }
}
"#;
    check(
        "X.java",
        text,
        &["adds", "many", "again"],
        &[2..=3, 5..=7, 9..=10],
    );
}

#[test]
fn cpp() {
    let text = r#"int code() { return 0; }

TEST(Suite, Name) {
  EXPECT_EQ(1, 1);
}
TEST_F(Fixture, Other) {}
TEST_P(Params, Third) {}

TEST_CASE("adds", "[math]") {
  REQUIRE(true);
}
TEST_CASE_METHOD(Fixture, "with one", "[tag]") {}

namespace n {
SCENARIO("a story") {}
}

RUN_CASE("x") {}
void TEST(int a) {}
TEST_CASE("no block");
"#;
    check(
        "x.cpp",
        text,
        &["TEST", "TEST_F", "TEST_P", "adds", "with one", "a story"],
        &[3..=5, 6..=6, 7..=7, 9..=11, 12..=12, 15..=15],
    );
}

#[test]
fn lua() {
    let text = r#"local function add() end

describe("add", function()
  it("adds", function() end)
end)

local x = it("not a statement")
it(add)
M.it("a method")
"#;
    check("x_spec.lua", text, &[], &[3..=5]);
}
