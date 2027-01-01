#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
//! Codegen (notes/data-model.md) checks that need no compiled output. The generated modules are
//! compiled and exercised by osis's integration tests (core/osis/build.rs, tests/it/codegen.rs).

use osis_schema::*;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/");

// Codegen warns on a `list<struct>`, notes/api.md.
#[test]
fn list_struct_warning() {
    let g = generate_file(std::path::Path::new(&format!("{DIR}tests/example.osis"))).unwrap();
    assert_eq!(g.warnings.len(), 1);
    assert!(g.warnings[0].contains("note:tasks.0"), "{:?}", g.warnings);
}

// notes/data-model.md: generated names are not injective in the schema's: a
// collision is a codegen error, not a duplicate item in the generated module.
#[test]
fn colliding_names_refused() {
    for (a, b) in [("a:b_c.0", "a_b:c.0"), ("x:y.1", "x:y_v1.0"), ("a:b_c.0", "a_b:c+.0"), (":AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA:x:y.0", "x:y^.0"), ("t:schema.0", "t:z.0")] {
        let d = |k: &str| format!("{}aspect {k}: int", if k.contains('+') { "ephemeral " } else if k.contains('^') { "admin " } else { "" });
        let src = format!("revision 1;\n{};\n{};\n", d(a), d(b));
        let s = parse("c.osis", &src).unwrap();
        let e = generate(&s, "c.osis", &src).unwrap_err();
        assert!(matches!(e, Error::Codegen(ref m) if m.contains("collides")), "{a} {b}: {e}");
    }
    for (src, needle) in [
        ("type a_b = int; type aB = int;", "generated name AB"),
        ("type vec = struct { a 0: int };", "generated name Vec"),
        ("type t = struct { a 0: int }; type u<T> = struct { a 0: T, b 1: t };", "parameter T"),
        ("type t = struct { a 0: int, A 1: int };", "name of A"),
        ("type t = struct { self 0: int, self_ 1: int };", "name of self_"),
        ("type t = enum { a_b 0, aB 1 };", "name of aB"),
        ("type t = map<string, t>;", "reaches itself"),
        ("type t = option<u>; type u = list<t>;", "reaches itself"),
    ] {
        let src = format!("revision 1;\n{src}");
        let e = generate(&parse("c.osis", &src).unwrap(), "c.osis", &src).unwrap_err();
        assert!(e.to_string().contains(needle), "{src}: {e}");
    }
    let src = "revision 1;\naspect x:y.0: int;\naspect x:y.1: int;\n";
    assert!(generate(&parse("c.osis", src).unwrap(), "c.osis", src).is_ok());
}
