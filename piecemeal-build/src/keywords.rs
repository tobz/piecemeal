//! Conversion of `.proto` names into valid, non-colliding Rust identifiers.
//!
//! Every identifier in generated code (module, file and directory names, type names, enum variants, and builder method
//! names) is produced by [`rust_ident`], via one of the [`IdentKind`]s:
//!
//! - Module, file and directory names, and field and oneof names (used for builder methods) are converted to
//!   `snake_case`. Type names and enum variants are kept as written in the `.proto` file. (The submodule for a
//!   message's nested types gets an extra trailing underscore if its name would be the message's own type name, as for
//!   a message named `foo`: see `Message::submodule_name`.)
//! - Characters that can't appear in an identifier are replaced with `_`, and names starting with a digit are prefixed
//!   with `_`.
//! - Rust keywords are escaped as raw identifiers (e.g. `type` becomes `r#type`) where Rust allows it. Keywords that
//!   can't be raw identifiers (`self`, `Self`, `super`, `crate` and `_`) get a trailing underscore instead (e.g.
//!   `self_`), as do keywords used as module names, so that a module's name is the same in Rust source as on disk (e.g.
//!   the package `foo.type` is written to `foo/type_.rs`, and is the module `foo::type_`).
//! - Module and type names that are primitive types used by generated code (e.g. `i32`) get a trailing underscore,
//!   since an item with that name would shadow the primitive.

use crate::types::to_snake_case;

/// The strict keywords of every Rust edition, up to and including 2024.
///
/// Generated code may be included in a crate of any edition, so this includes keywords added in the 2018 edition
/// (`async`, `await`, and `dyn`). Weak (contextual) keywords, such as `union`, `macro_rules`, `raw`, `safe` and
/// `'static`, are valid identifiers in the positions generated code uses them, so they aren't escaped.
const STRICT_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum", "extern",
    "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move", "mut", "pub",
    "ref", "return", "self", "Self", "static", "struct", "super", "trait", "true", "type",
    "unsafe", "use", "where", "while",
];

/// The keywords reserved for future use in every Rust edition, up to and including 2024 (including `try`, reserved in
/// the 2018 edition, and `gen`, reserved in the 2024 edition).
const RESERVED_KEYWORDS: &[&str] = &[
    "abstract", "become", "box", "do", "final", "gen", "macro", "override", "priv", "try",
    "typeof", "unsized", "virtual", "yield",
];

/// Keywords that can't be used as raw identifiers.
const NON_RAW_KEYWORDS: &[&str] = &["_", "crate", "self", "Self", "super"];

/// The primitive types that generated code refers to by name.
///
/// A module or type with one of these names would shadow the primitive, so they get a trailing underscore. Other
/// standard library and `piecemeal` names (e.g. `Result`, `Option`, `Writer`) don't need escaping, as generated code
/// refers to them by fully qualified paths.
const PRIMITIVE_TYPES: &[&str] = &[
    "bool", "f32", "f64", "i32", "i64", "str", "u8", "u32", "u64",
];

/// The kind of item that an identifier names, which determines how it is formed by [`rust_ident`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IdentKind {
    /// A module, which is also the name of a file or directory: `snake_case`, never a raw identifier.
    Module,
    /// A type (message or enum): kept as written, and may be a raw identifier.
    Type,
    /// An enum variant: kept as written, and may be a raw identifier.
    Variant,
    /// A field or oneof, naming builder methods: `snake_case`, and may be a raw identifier.
    Field,
}

/// Converts `name`, as written in a `.proto` file (or the stem of a `.proto` file name), into a Rust identifier of the
/// given kind.
///
/// See the [module documentation](self) for the rules applied. The result is always a valid Rust identifier, and is
/// stable: converting the result again (with [`unraw`] applied first) yields the same identifier.
pub(crate) fn rust_ident(name: &str, kind: IdentKind) -> String {
    let mut ident = match kind {
        IdentKind::Module | IdentKind::Field => to_snake_case(name),
        IdentKind::Type | IdentKind::Variant => name.to_string(),
    };
    ident = ident
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if ident.is_empty() {
        ident.push('_');
    }
    if ident.starts_with(|c: char| c.is_ascii_digit()) {
        ident.insert(0, '_');
    }

    // `_` isn't an identifier at all, so it's treated like a keyword that can't be raw.
    let is_keyword = ident == "_"
        || STRICT_KEYWORDS.contains(&ident.as_str())
        || RESERVED_KEYWORDS.contains(&ident.as_str());
    let shadows_primitive = matches!(kind, IdentKind::Module | IdentKind::Type)
        && PRIMITIVE_TYPES.contains(&ident.as_str());
    let raw_allowed = kind != IdentKind::Module && !NON_RAW_KEYWORDS.contains(&ident.as_str());

    if is_keyword && raw_allowed {
        ident.insert_str(0, "r#");
    } else if is_keyword || shadows_primitive {
        ident.push('_');
    }
    ident
}

/// Converts a package name (e.g. `foo.Bar.type`) into the dotted path of the module generated for it (e.g.
/// `foo.bar.type_`), converting each segment with [`IdentKind::Module`].
pub(crate) fn module_path(package: &str) -> String {
    package
        .split('.')
        .map(|segment| rust_ident(segment, IdentKind::Module))
        .collect::<Vec<_>>()
        .join(".")
}

/// Strips the `r#` prefix from a raw identifier, giving the name as it appears in derived identifiers (e.g. the
/// builder `typeBuilder` for the message `r#type`) and in documentation.
pub(crate) fn unraw(ident: &str) -> &str {
    ident.strip_prefix("r#").unwrap_or(ident)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keywords_become_raw_identifiers() {
        for kw in [
            "type", "match", "fn", "impl", "async", "await", "dyn", "try", "macro", "gen",
            "abstract", "become", "box", "do", "final", "override", "priv", "typeof", "unsized",
            "virtual", "yield",
        ] {
            assert_eq!(rust_ident(kw, IdentKind::Field), format!("r#{kw}"));
            assert_eq!(rust_ident(kw, IdentKind::Type), format!("r#{kw}"));
            assert_eq!(rust_ident(kw, IdentKind::Variant), format!("r#{kw}"));
        }
    }

    #[test]
    fn every_keyword_is_escaped() {
        for kw in STRICT_KEYWORDS.iter().chain(RESERVED_KEYWORDS) {
            // (Modules are snake_cased, so `Self` becomes `self_`; see `non_raw_keywords_get_a_suffix`.)
            let kinds: &[IdentKind] = if *kw == "Self" {
                &[IdentKind::Type, IdentKind::Variant]
            } else {
                &[IdentKind::Module, IdentKind::Type, IdentKind::Variant]
            };
            for &kind in kinds {
                let ident = rust_ident(kw, kind);
                assert!(
                    ident == format!("r#{kw}") || ident == format!("{kw}_"),
                    "{kw} as {kind:?} gave {ident}"
                );
                assert_eq!(
                    ident.starts_with("r#"),
                    kind != IdentKind::Module && !NON_RAW_KEYWORDS.contains(kw)
                );
            }
        }
    }

    #[test]
    fn non_raw_keywords_get_a_suffix() {
        for kw in ["self", "super", "crate"] {
            assert_eq!(rust_ident(kw, IdentKind::Field), format!("{kw}_"));
            assert_eq!(rust_ident(kw, IdentKind::Type), format!("{kw}_"));
        }
        assert_eq!(rust_ident("Self", IdentKind::Type), "Self_");
        assert_eq!(rust_ident("Self", IdentKind::Variant), "Self_");
        // `Self` is snake_cased to `self` for fields and modules.
        assert_eq!(rust_ident("Self", IdentKind::Field), "self_");
        assert_eq!(rust_ident("_", IdentKind::Field), "__");
        assert_eq!(rust_ident("_", IdentKind::Variant), "__");
    }

    #[test]
    fn module_keywords_get_a_suffix() {
        for kw in [
            "type", "async", "gen", "try", "match", "self", "super", "crate",
        ] {
            assert_eq!(rust_ident(kw, IdentKind::Module), format!("{kw}_"));
        }
        assert_eq!(rust_ident("Type", IdentKind::Module), "type_");
    }

    #[test]
    fn weak_keywords_are_not_escaped() {
        for kw in ["union", "macro_rules", "raw", "safe"] {
            assert_eq!(rust_ident(kw, IdentKind::Field), kw);
            assert_eq!(rust_ident(kw, IdentKind::Type), kw);
            assert_eq!(rust_ident(kw, IdentKind::Module), kw);
        }
    }

    #[test]
    fn non_keywords_unchanged() {
        assert_eq!(rust_ident("field_name", IdentKind::Field), "field_name");
        assert_eq!(rust_ident("Message", IdentKind::Type), "Message");
        assert_eq!(rust_ident("VALUE_ONE", IdentKind::Variant), "VALUE_ONE");
        assert_eq!(rust_ident("pkg", IdentKind::Module), "pkg");
        // No longer reserved since before Rust 1.0.
        for name in ["alignof", "offsetof", "pure", "sizeof"] {
            assert_eq!(rust_ident(name, IdentKind::Field), name);
        }
    }

    #[test]
    fn std_and_runtime_names_not_escaped() {
        // Generated code uses fully qualified paths for standard library and runtime items, so these names can be used
        // as-is.
        for name in [
            "String", "Vec", "Option", "Result", "Box", "HashMap", "Ok", "Err", "Some", "None",
            "Default", "Writer", "Write", "Cow",
        ] {
            assert_eq!(rust_ident(name, IdentKind::Type), name);
        }
    }

    #[test]
    fn primitives_escaped_only_where_they_would_shadow() {
        for prim in PRIMITIVE_TYPES {
            assert_eq!(rust_ident(prim, IdentKind::Type), format!("{prim}_"));
            assert_eq!(rust_ident(prim, IdentKind::Module), format!("{prim}_"));
            // Methods and variants can't shadow a type.
            assert_eq!(rust_ident(prim, IdentKind::Field), *prim);
            assert_eq!(rust_ident(prim, IdentKind::Variant), *prim);
        }
    }

    #[test]
    fn snake_case_for_modules_and_fields() {
        assert_eq!(rust_ident("FooBar", IdentKind::Module), "foo_bar");
        assert_eq!(rust_ident("fooBar", IdentKind::Field), "foo_bar");
        assert_eq!(rust_ident("FooBar", IdentKind::Type), "FooBar");
    }

    #[test]
    fn invalid_characters_and_leading_digits() {
        assert_eq!(rust_ident("my-file", IdentKind::Module), "my_file");
        assert_eq!(rust_ident("my file.v2", IdentKind::Module), "my_file_v2");
        assert_eq!(rust_ident("1st", IdentKind::Module), "_1st");
        assert_eq!(rust_ident("_1", IdentKind::Field), "_1");
        assert_eq!(rust_ident("", IdentKind::Field), "__");
        assert_eq!(rust_ident("caf\u{e9}", IdentKind::Module), "caf_");
    }

    #[test]
    fn idempotent() {
        for kind in [
            IdentKind::Module,
            IdentKind::Type,
            IdentKind::Variant,
            IdentKind::Field,
        ] {
            for name in [
                "type", "self", "Self", "_", "i32", "FooBar", "1st", "foo_bar", "gen",
            ] {
                let once = rust_ident(name, kind);
                assert_eq!(rust_ident(unraw(&once), kind), once, "{name} as {kind:?}");
            }
        }
    }

    #[test]
    fn module_paths() {
        assert_eq!(module_path("foo.bar"), "foo.bar");
        assert_eq!(module_path("Foo.Bar"), "foo.bar");
        assert_eq!(module_path("com.MyCompany.APIv2"), "com.my_company.ap_iv2");
        assert_eq!(
            module_path("async.type.self.gen"),
            "async_.type_.self_.gen_"
        );
    }

    #[test]
    fn unraw_strips_prefix() {
        assert_eq!(unraw("r#type"), "type");
        assert_eq!(unraw("type_"), "type_");
        assert_eq!(unraw("plain"), "plain");
    }
}
