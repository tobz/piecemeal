//! Conformance tests for `piecemeal` code generation.
//!
//! This crate serves as an integration test. If this crate compiles successfully, it means:
//!
//! 1. All test proto files were parsed correctly.
//! 2. Code generation succeeded for all protos.
//! 3. The generated Rust code compiles correctly.
//!
//! Runtime tests in the `tests` module further verify that the generated builders work correctly, and roundtrip tests
//! decode with `prost` to verify the output is valid Protocol Buffers.

#![allow(dead_code)]
#![allow(unused_imports)]

/// `piecemeal`-generated builders for encoding protobuf messages.
///
/// Generated code must compile without warnings (e.g. `non_snake_case` or `non_camel_case_types` for names taken from
/// `.proto` files), so warnings are denied here, overriding the crate-level `allow`s above.
#[deny(warnings)]
pub mod protos {
    include!(concat!(env!("OUT_DIR"), "/protos/piecemeal/mod.rs"));
}

/// `prost`-generated structs for decoding protobuf messages (used in roundtrip tests).
#[cfg(test)]
pub mod prost_protos {
    pub mod scalars {
        pub mod all_scalar_types {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/scalars.all_scalar_types.rs"
            ));
        }
    }
    pub mod enums {
        pub mod basic_enum {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/enums.basic_enum.rs"
            ));
        }
        pub mod repeated_enum {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/enums.repeated_enum.rs"
            ));
        }
        pub mod repeated_enum_proto2 {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/enums.repeated_enum_proto2.rs"
            ));
        }
        pub mod enum_alias {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/enums.enum_alias.rs"
            ));
        }
    }
    pub mod messages {
        pub mod nested_messages {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/messages.nested_messages.rs"
            ));
        }
        pub mod empty_message {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/messages.empty_message.rs"
            ));
        }
        pub mod repeated_messages {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/messages.repeated_messages.rs"
            ));
        }
    }
    pub mod oneofs {
        pub mod keyword_messages {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/oneofs.keyword_messages.rs"
            ));
        }
        pub mod child_package {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/oneofs.child_package.rs"
            ));
            pub mod other_package {
                include!(concat!(
                    env!("OUT_DIR"),
                    "/protos/prost/oneofs.child_package.other.rs"
                ));
            }
        }
        pub mod basic_oneof {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/oneofs.basic_oneof.rs"
            ));
        }
        pub mod same_name_oneofs {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/oneofs.same_name_oneofs.rs"
            ));
        }
    }
    pub mod repeated {
        pub mod repeated_scalars {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/repeated.repeated_scalars.rs"
            ));
        }
    }
    pub mod maps {
        pub mod map_scalar_scalar {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/maps.map_scalar_scalar.rs"
            ));
        }
        pub mod map_scalar_message {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/maps.map_scalar_message.rs"
            ));
        }
        pub mod map_more_types {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/maps.map_more_types.rs"
            ));
        }
        pub mod map_enum {
            include!(concat!(env!("OUT_DIR"), "/protos/prost/maps.map_enum.rs"));
        }
    }
    pub mod imports {
        pub mod base_types {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/imports.base_types.rs"
            ));
        }
        pub mod importing_file {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/imports.importing_file.rs"
            ));
        }
    }
    pub mod edge_cases {
        pub mod value_conversions {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.value_conversions.rs"
            ));
        }
        pub mod runtime_name_collisions {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.runtime_name_collisions.rs"
            ));
        }
        pub mod reserved_snake_case_name {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.reserved_snake_case_name.rs"
            ));
        }
        pub mod reserved_keywords {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.reserved_keywords.rs"
            ));
        }
        pub mod proto2_defaults {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.proto2_defaults.rs"
            ));
        }
        pub mod field_option_lists {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.field_option_lists.rs"
            ));
        }
        pub mod doc_comments {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.doc_comments.rs"
            ));
        }
        pub mod upper_case {
            pub mod mixed_case_pkg {
                include!(concat!(
                    env!("OUT_DIR"),
                    "/protos/prost/edge_cases.upper_case.mixed_case_pkg.rs"
                ));
            }
        }
        /// The package `edge_cases.async.type.self.gen.try.match.crate.super`.
        pub mod keyword_package {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.r#async.r#type.self_.r#gen.r#try.r#match.crate_.super_.rs"
            ));
        }
        pub mod field_option_lists_proto3 {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/edge_cases.field_option_lists_proto3.rs"
            ));
        }
    }
    pub mod edge_values {
        include!(concat!(env!("OUT_DIR"), "/protos/prost/edge_values.rs"));
    }
    pub mod edge_values_proto2 {
        include!(concat!(
            env!("OUT_DIR"),
            "/protos/prost/edge_values_proto2.rs"
        ));
    }
    pub mod property {
        include!(concat!(env!("OUT_DIR"), "/protos/prost/property.rs"));
    }
    pub mod property_proto2 {
        include!(concat!(env!("OUT_DIR"), "/protos/prost/property_proto2.rs"));
    }
    pub mod packing {
        pub mod mixed_syntax {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/packing.mixed_syntax.rs"
            ));
        }
        pub mod map_value_nested {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/packing.map_value_nested.rs"
            ));
        }
    }
    pub mod parser {
        pub mod features {
            include!(concat!(env!("OUT_DIR"), "/protos/prost/parser.features.rs"));
        }
        pub mod deps {
            include!(concat!(env!("OUT_DIR"), "/protos/prost/parser.deps.rs"));
        }
        pub mod weak_deps {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/parser.weak_deps.rs"
            ));
        }
        pub mod uses_public {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/parser.uses_public.rs"
            ));
        }
        pub mod proto2_features {
            include!(concat!(
                env!("OUT_DIR"),
                "/protos/prost/parser.proto2_features.rs"
            ));
        }
    }
}

#[cfg(test)]
mod tests;
