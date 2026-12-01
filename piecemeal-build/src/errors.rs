//! Errors that can occur during code generation.

use std::{fmt, io, path::PathBuf};

/// An error encountered while generating code from Protocol Buffers definitions.
///
/// This enum is non-exhaustive: new variants may be added in minor releases, as more problems with `.proto` files are
/// detected.
///
/// # Error sources
///
/// Variants that wrap an [`io::Error`] together with some context (such as [`ReadInputFile`](Self::ReadInputFile))
/// describe only the context in their `Display` output, and return the underlying I/O error from
/// [`source`](std::error::Error::source), following the usual convention for error chains. [`Io`](Self::Io), which has
/// no context of its own, displays the underlying I/O error directly.
///
/// # Matching
///
/// Variants with named fields are themselves non-exhaustive, so that more context can be added to them in minor
/// releases: match them with `..`, as in `Error::DuplicateFieldName { message, name, .. }`.
///
/// # Example
///
/// In a build script, returning the error from `main` is usually all that's needed: the build fails, and the error's
/// message is shown. (Its `Debug` output, which Rust prints when `main` returns an error, is the same as its `Display`
/// output, followed by the chain of [`source`](std::error::Error::source) errors, if any.) It can also be inspected:
///
/// ```
/// use piecemeal_build::{ConfigBuilder, Error};
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// # let dir = tempfile::tempdir()?;
/// let proto = dir.path().join("broken.proto");
/// std::fs::write(&proto, "syntax = \"proto3\";\nmessage A {\n    int32 x = 1\n}\n")?;
///
/// let error = ConfigBuilder::new()
///     .input_files(&[&proto])
///     .output_dir(dir.path().join("out"))
///     .compile()
///     .unwrap_err();
///
/// match &error {
///     Error::Parse { file, line, column, .. } => {
///         assert_eq!(file, &proto);
///         assert_eq!((*line, *column), (4, 1));
///     }
///     other => panic!("unexpected error: {other}"),
/// }
/// assert!(error.to_string().ends_with("broken.proto:4:1: expected `;`, found `}`"));
/// // `main` returning the error prints the same message.
/// assert_eq!(format!("{error:?}"), error.to_string());
///
/// // Configuration problems are reported too.
/// assert!(matches!(ConfigBuilder::new().compile(), Err(Error::NoInputFiles)));
/// # Ok(())
/// # }
/// ```
#[non_exhaustive]
pub enum Error {
    /// An I/O error that isn't attributable to a specific input or output file, such as an error while writing
    /// generated code.
    Io(io::Error),

    /// Failed to read an input (or imported) `.proto` file.
    #[non_exhaustive]
    ReadInputFile {
        /// The path of the file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// Failed to create an output directory (either the configured output directory, or one of the directories
    /// generated for nested packages).
    #[non_exhaustive]
    CreateOutputDirectory {
        /// The path of the directory.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// Failed to create an output file.
    #[non_exhaustive]
    CreateOutputFile {
        /// The path of the file.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },

    /// A `.proto` file has a syntax error, or uses syntax that isn't supported.
    #[non_exhaustive]
    Parse {
        /// The path of the `.proto` file.
        file: PathBuf,
        /// The line of the error, starting at 1.
        line: usize,
        /// The column of the error, in characters (not bytes), starting at 1.
        column: usize,
        /// A description of the error.
        message: String,
    },

    /// A `.proto` file uses a valid Protocol Buffers feature that piecemeal doesn't support, such as editions
    /// (`edition = "2023";`) or group fields.
    #[non_exhaustive]
    Unsupported {
        /// The path of the `.proto` file.
        file: PathBuf,
        /// The line where the unsupported feature is used, starting at 1.
        line: usize,
        /// The column where the unsupported feature is used, in characters (not bytes), starting at 1.
        column: usize,
        /// A description of the unsupported feature.
        message: String,
    },

    /// No input files were provided.
    NoInputFiles,

    /// A configured input file does not exist.
    InputFileDoesNotExist(PathBuf),

    /// A file path has no file name, or a file name that isn't valid UTF-8, so no Rust module name can be derived from
    /// it.
    InvalidFileName(PathBuf),

    /// An imported file could not be found in any of the include paths, or relative to the importing file.
    #[non_exhaustive]
    ImportNotFound {
        /// The path of the import, as written in the `.proto` file.
        import: PathBuf,
        /// The path of the file containing the import.
        file: PathBuf,
    },

    /// A `.proto` file imports itself, directly or through other imports.
    #[non_exhaustive]
    ImportCycle {
        /// The path of the import that closes the cycle, as written in the `.proto` file.
        import: PathBuf,
        /// The path of the file containing the import.
        file: PathBuf,
        /// The files in the cycle, in import order, starting and ending with the file that imports itself.
        cycle: Vec<PathBuf>,
    },

    /// A field's type is defined in an imported file that isn't one of the input files, so no code is generated for
    /// it, and the code generated for the field couldn't compile.
    #[non_exhaustive]
    MissingInputFile {
        /// The path of the `.proto` file defining the field.
        file: PathBuf,
        /// The line of the field, starting at 1.
        line: usize,
        /// The column of the field, in characters (not bytes), starting at 1.
        column: usize,
        /// The fully qualified name of the field (e.g. `pkg.Message.field`).
        field: String,
        /// The fully qualified name of the field's type (e.g. `other.pkg.Type`).
        name: String,
        /// The path of the imported `.proto` file defining the type, which should be added to the input files.
        defined_in: PathBuf,
    },

    /// A message field is invalid or unsupported, such as a map field whose key isn't an integral or string type.
    #[non_exhaustive]
    InvalidField {
        /// The name of the message.
        message: String,
        /// The name of the field.
        field: String,
        /// A description of the problem.
        reason: String,
    },

    /// A field uses a name that its message reserves.
    #[non_exhaustive]
    ReservedFieldName {
        /// The name of the message.
        message: String,
        /// The name of the field.
        field: String,
    },

    /// A field uses a number that its message reserves.
    #[non_exhaustive]
    ReservedFieldNumber {
        /// The name of the message.
        message: String,
        /// The name of the field.
        field: String,
        /// The field number.
        number: u32,
    },

    /// The message or enum type of a field was not found.
    #[non_exhaustive]
    MessageOrEnumNotFound {
        /// The path of the `.proto` file defining the field.
        file: PathBuf,
        /// The line of the field's type, starting at 1.
        line: usize,
        /// The column of the field's type, in characters (not bytes), starting at 1.
        column: usize,
        /// The name of the type, as written in the `.proto` file.
        name: String,
        /// The fully qualified name of the message containing the field (e.g. `pkg.Outer.Inner`).
        message: String,
        /// The name of the field.
        field: String,
    },

    /// The default value of an enum field is not a value of the enum.
    #[non_exhaustive]
    InvalidDefaultEnum {
        /// The name of the message.
        message: String,
        /// The name of the field.
        field: String,
        /// The default value, as written in the `.proto` file.
        default: String,
        /// The name of the enum.
        enumeration: String,
    },

    /// A field number is outside the valid range (`1..=536870911`), or inside the range reserved for the Protocol
    /// Buffers implementation (`19000..=19999`).
    #[non_exhaustive]
    InvalidFieldNumber {
        /// The name of the message.
        message: String,
        /// The name of the field.
        field: String,
        /// The field number.
        number: u32,
    },

    /// Two fields (or a field and a oneof) within the same message share a name.
    #[non_exhaustive]
    DuplicateFieldName {
        /// The name of the message.
        message: String,
        /// The name used more than once.
        name: String,
    },

    /// Two fields within the same message share a field number.
    #[non_exhaustive]
    DuplicateFieldNumber {
        /// The name of the message.
        message: String,
        /// The field number used more than once.
        number: u32,
        /// The name of the first field using the number.
        first: String,
        /// The name of the second field using the number.
        second: String,
    },

    /// An enum definition is invalid, or an enum is used where it isn't allowed (such as an enum whose first value isn't
    /// 0, as the value of a map field).
    #[non_exhaustive]
    InvalidEnum {
        /// The name of the enum.
        enumeration: String,
        /// A description of the problem.
        reason: String,
    },

    /// Two distinct definitions in the `.proto` file(s) would produce the same identifier in the generated Rust code.
    #[non_exhaustive]
    GeneratedNameCollision {
        /// The Rust module path in which the collision occurs, relative to the output directory (empty for the root
        /// module, whose items are the modules generated for each package and file).
        module: String,
        /// The colliding Rust identifier.
        name: String,
        /// A description of the definitions that collide.
        conflict: String,
    },

    /// The `OUT_DIR` environment variable is not set.
    OutDirNotSet,

    /// An absolute path (or, on Windows, a path with a root or a drive prefix) was provided where a relative path was
    /// required.
    AbsolutePathNotAllowed(PathBuf),

    /// No output directory was configured, and the `OUT_DIR` environment variable (which Cargo sets for build scripts)
    /// is not set.
    NoOutputDirectory,

    /// Failed to delete a stale generated file (one generated by a previous compilation, but no longer generated) or
    /// a directory left empty by deleting them, or to list the contents of a directory while looking for them.
    #[non_exhaustive]
    PruneStaleOutput {
        /// The path of the file or directory.
        path: PathBuf,
        /// The underlying I/O error.
        source: io::Error,
    },
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            // `Io` displays the I/O error itself, so its source is the I/O error's own source.
            Self::Io(e) => e.source(),
            Self::ReadInputFile { source, .. }
            | Self::CreateOutputDirectory { source, .. }
            | Self::CreateOutputFile { source, .. }
            | Self::PruneStaleOutput { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => fmt::Display::fmt(e, f),
            Self::ReadInputFile { path, .. } => {
                write!(f, "failed to read input file '{}'", path.display())
            }
            Self::CreateOutputDirectory { path, .. } => {
                write!(f, "failed to create output directory '{}'", path.display())
            }
            Self::CreateOutputFile { path, .. } => {
                write!(f, "failed to create output file '{}'", path.display())
            }
            Self::Parse {
                file,
                line,
                column,
                message,
            } => write!(f, "{}:{line}:{column}: {message}", file.display()),
            Self::Unsupported {
                file,
                line,
                column,
                message,
            } => write!(
                f,
                "{}:{line}:{column}: unsupported: {message}",
                file.display()
            ),
            Self::NoInputFiles => write!(f, "no input files were provided"),
            Self::InputFileDoesNotExist(path) => {
                write!(f, "input file '{}' does not exist", path.display())
            }
            Self::InvalidFileName(path) => write!(
                f,
                "cannot derive a module name from '{}': the file name is missing or not valid UTF-8",
                path.display()
            ),
            Self::ImportNotFound { import, file } => write!(
                f,
                "import '{}' in '{}' was not found in any include path, or relative to the importing file",
                import.display(),
                file.display()
            ),
            Self::ImportCycle {
                import,
                file,
                cycle,
            } => {
                write!(
                    f,
                    "import '{}' in '{}' creates an import cycle: ",
                    import.display(),
                    file.display()
                )?;
                for (i, path) in cycle.iter().enumerate() {
                    if i > 0 {
                        write!(f, " -> ")?;
                    }
                    write!(f, "{}", path.display())?;
                }
                Ok(())
            }
            Self::MissingInputFile {
                file,
                line,
                column,
                field,
                name,
                defined_in,
            } => write!(
                f,
                "{}:{line}:{column}: field {field} uses {name}, which is defined in '{}': that \
                 file is imported, but isn't one of the input files, so no code is generated for it (add it to the \
                 input files)",
                file.display(),
                defined_in.display()
            ),
            Self::InvalidField {
                message,
                field,
                reason,
            } => write!(f, "invalid field '{field}' in message {message}: {reason}"),
            Self::ReservedFieldName { message, field } => write!(
                f,
                "field '{field}' in message {message} uses a reserved field name"
            ),
            Self::ReservedFieldNumber {
                message,
                field,
                number,
            } => write!(
                f,
                "field '{field}' in message {message} uses reserved field number {number}"
            ),
            Self::MessageOrEnumNotFound {
                file,
                line,
                column,
                name,
                message,
                field,
            } => write!(
                f,
                "{}:{line}:{column}: could not find message or enum '{name}', the type of field '{field}' in message \
                 {message}",
                file.display()
            ),
            Self::InvalidDefaultEnum {
                message,
                field,
                default,
                enumeration,
            } => write!(
                f,
                "field '{field}' in message {message} has default value '{default}', which is not a value of enum \
                 {enumeration}"
            ),
            Self::InvalidFieldNumber {
                message,
                field,
                number,
            } => {
                write!(
                    f,
                    "field '{field}' in message {message} has number {number}, "
                )?;
                if (19000..=19999).contains(number) {
                    write!(
                        f,
                        "but field numbers 19000..=19999 are reserved for the Protocol Buffers implementation"
                    )
                } else {
                    write!(f, "but field numbers must be in the range 1..=536870911")
                }
            }
            Self::DuplicateFieldName { message, name } => write!(
                f,
                "the name '{name}' is used by more than one field or oneof in message {message}"
            ),
            Self::DuplicateFieldNumber {
                message,
                number,
                first,
                second,
            } => write!(
                f,
                "field number {number} is used by both '{first}' and '{second}' in message {message}"
            ),
            Self::InvalidEnum {
                enumeration,
                reason,
            } => write!(f, "invalid enum {enumeration}: {reason}"),
            Self::GeneratedNameCollision {
                module,
                name,
                conflict,
            } => {
                write!(f, "generated Rust name collision")?;
                if !module.is_empty() {
                    write!(f, " in module `{module}`")?;
                }
                write!(f, ": `{name}` {conflict}")
            }
            Self::OutDirNotSet => write!(f, "the OUT_DIR environment variable is not set"),
            Self::AbsolutePathNotAllowed(path) => write!(
                f,
                "absolute path '{}' not allowed; a relative path is required",
                path.display()
            ),
            Self::NoOutputDirectory => write!(
                f,
                "no output directory was configured, and the OUT_DIR environment variable is not set (configure one \
                 with `ConfigBuilder::output_dir`, or run in a build script)"
            ),
            Self::PruneStaleOutput { path, .. } => write!(
                f,
                "failed to delete stale generated output '{}'",
                path.display()
            ),
        }
    }
}

/// Formats the error as its `Display` output, followed by its chain of [`source`](std::error::Error::source) errors,
/// so that a build script whose `main` returns the error prints a readable message.
impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)?;
        let mut source = std::error::Error::source(self);
        if source.is_some() {
            write!(f, "\n\nCaused by:")?;
        }
        while let Some(error) = source {
            write!(f, "\n    {error}")?;
            source = error.source();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use super::*;

    #[test]
    fn debug_is_display_with_source_chain() {
        let err = Error::Parse {
            file: PathBuf::from("a.proto"),
            line: 3,
            column: 14,
            message: "expected `;`, found `}`".to_string(),
        };
        assert_eq!(format!("{err:?}"), "a.proto:3:14: expected `;`, found `}`");
        assert_eq!(format!("{err:#?}"), err.to_string());

        let err = Error::ReadInputFile {
            path: PathBuf::from("protos/a.proto"),
            source: io::Error::new(io::ErrorKind::NotFound, "no such file"),
        };
        assert_eq!(
            format!("{err:?}"),
            "failed to read input file 'protos/a.proto'\n\nCaused by:\n    no such file"
        );
    }

    #[test]
    fn import_cycle_display() {
        let err = Error::ImportCycle {
            import: PathBuf::from("a.proto"),
            file: PathBuf::from("protos/b.proto"),
            cycle: vec![
                PathBuf::from("protos/a.proto"),
                PathBuf::from("protos/b.proto"),
                PathBuf::from("protos/a.proto"),
            ],
        };
        assert_eq!(
            err.to_string(),
            "import 'a.proto' in 'protos/b.proto' creates an import cycle: protos/a.proto -> protos/b.proto -> \
             protos/a.proto"
        );
    }

    #[test]
    fn io_errors_with_context_expose_source() {
        let err = Error::ReadInputFile {
            path: PathBuf::from("protos/a.proto"),
            source: io::Error::new(io::ErrorKind::NotFound, "no such file"),
        };
        assert_eq!(
            err.to_string(),
            "failed to read input file 'protos/a.proto'"
        );
        let source = err.source().expect("source");
        assert_eq!(source.to_string(), "no such file");

        let err = Error::CreateOutputDirectory {
            path: PathBuf::from("out"),
            source: io::Error::other("denied"),
        };
        assert_eq!(err.source().unwrap().to_string(), "denied");
    }

    #[test]
    fn bare_io_error_is_transparent() {
        let err = Error::from(io::Error::other("disk full"));
        assert_eq!(err.to_string(), "disk full");
        assert!(err.source().is_none());
    }

    #[test]
    fn parse_error_display() {
        let err = Error::Parse {
            file: PathBuf::from("a.proto"),
            line: 3,
            column: 14,
            message: "expected `;`, found `}`".to_string(),
        };
        assert_eq!(err.to_string(), "a.proto:3:14: expected `;`, found `}`");
        assert!(err.source().is_none());

        let err = Error::Unsupported {
            file: PathBuf::from("a.proto"),
            line: 1,
            column: 1,
            message: "editions are not supported".to_string(),
        };
        assert_eq!(
            err.to_string(),
            "a.proto:1:1: unsupported: editions are not supported"
        );
        assert!(err.source().is_none());
    }

    #[test]
    fn structured_validation_errors_display() {
        let err = Error::InvalidFieldNumber {
            message: "M".into(),
            field: "f".into(),
            number: 0,
        };
        assert_eq!(
            err.to_string(),
            "field 'f' in message M has number 0, but field numbers must be in the range 1..=536870911"
        );
        let err = Error::InvalidFieldNumber {
            message: "M".into(),
            field: "f".into(),
            number: 19000,
        };
        assert!(
            err.to_string()
                .ends_with("reserved for the Protocol Buffers implementation")
        );

        let err = Error::DuplicateFieldNumber {
            message: "M".into(),
            number: 1,
            first: "a".into(),
            second: "b".into(),
        };
        assert_eq!(
            err.to_string(),
            "field number 1 is used by both 'a' and 'b' in message M"
        );

        let err = Error::MessageOrEnumNotFound {
            file: "a/b.proto".into(),
            line: 3,
            column: 5,
            name: "Missing".into(),
            message: "pkg.M".into(),
            field: "f".into(),
        };
        assert_eq!(
            err.to_string(),
            "a/b.proto:3:5: could not find message or enum 'Missing', the type of field 'f' in message pkg.M"
        );
    }

    #[test]
    fn error_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync + 'static>() {}
        assert_send_sync::<Error>();
    }
}
