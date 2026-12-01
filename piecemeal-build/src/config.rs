use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::io::{self, BufRead as _, BufReader, Write};
use std::path::{Component, Path, PathBuf};

use crate::comments;
use crate::errors::Error;
use crate::types::{FileDescriptor, GENERATED_CODE_ALLOWED_LINTS, ImportContext, MAGIC_HEADER};

/// Configuration builder for Protocol Buffers code generation.
///
/// Create one with [`new`](Self::new), configure it with the other methods (each of which takes and returns the
/// builder), and generate code with [`compile`](Self::compile). See the [crate documentation](crate) for an overview
/// of the options, and of the generated code.
///
/// # Example
///
/// ```
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// # let dir = tempfile::tempdir()?;
/// // In a build script, these would usually be relative paths, such as `protos`.
/// let protos = dir.path().join("protos");
/// let out_dir = dir.path().join("out");
/// # std::fs::create_dir(&protos)?;
/// std::fs::write(
///     protos.join("greeting.proto"),
///     r#"
///         syntax = "proto3";
///         package hello;
///
///         message Greeting {
///             string text = 1;
///         }
///     "#,
/// )?;
///
/// piecemeal_build::ConfigBuilder::new()
///     .input_files(&[protos.join("greeting.proto")])
///     .include_paths(&[&protos])
///     // In a build script, leave this out to write to `OUT_DIR`.
///     .output_dir(&out_dir)
///     .compile()?;
///
/// let code = std::fs::read_to_string(out_dir.join("hello.rs"))?;
/// assert!(code.contains("pub struct GreetingBuilder"));
/// assert!(std::fs::read_to_string(out_dir.join("mod.rs"))?.contains("pub mod hello;"));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct ConfigBuilder {
    input_files: Vec<PathBuf>,
    output_dir: Option<PathBuf>,
    include_paths: Vec<PathBuf>,
    crate_path: String,
    emit_rerun_if_changed: Option<bool>,
}

impl Default for ConfigBuilder {
    fn default() -> Self {
        Self {
            input_files: Vec::new(),
            output_dir: None,
            include_paths: Vec::new(),
            crate_path: "::piecemeal".to_string(),
            emit_rerun_if_changed: None,
        }
    }
}

impl ConfigBuilder {
    /// Creates a new, empty `ConfigBuilder`.
    ///
    /// Use the builder methods to configure input files, output directory, and include paths,
    /// then call [`compile()`](Self::compile) to generate code.
    ///
    /// # Example
    ///
    /// In a build script, the generated code is written to `OUT_DIR` by default:
    ///
    /// ```no_run
    /// # fn main() -> Result<(), piecemeal_build::Error> {
    /// piecemeal_build::ConfigBuilder::new()
    ///     .input_files(&["protos/messages.proto"])
    ///     .include_paths(&["protos"])
    ///     .compile()?;
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// and included in the crate with:
    ///
    /// ```ignore
    /// pub mod protos {
    ///     include!(concat!(env!("OUT_DIR"), "/mod.rs"));
    /// }
    /// ```
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the input `.proto` files to compile.
    ///
    /// Code is generated for every definition in these files, but not for the files they import: if a file imports
    /// another to use its types, both must be input files (in the same call to [`compile`](Self::compile)), or
    /// `compile` fails with [`Error::MissingInputFile`]. Relative paths are relative to the current directory, which
    /// for build scripts is the package's root directory. A file listed more than once is only compiled once.
    ///
    /// This replaces any previously configured input files.
    ///
    /// ```
    /// let config = piecemeal_build::ConfigBuilder::new()
    ///     .input_files(&["protos/orders.proto", "protos/common.proto"]);
    /// ```
    pub fn input_files<I>(mut self, files: &[I]) -> Self
    where
        I: AsRef<Path>,
    {
        self.input_files = files.iter().map(|f| f.as_ref().to_path_buf()).collect();
        self
    }

    /// Sets the output directory for generated code.
    ///
    /// The path is used as-is. If you want to resolve a relative path against
    /// Cargo's `OUT_DIR`, use [`cargo_output_dir()`](Self::cargo_output_dir) instead.
    ///
    /// If no output directory is set, the generated code is written to `OUT_DIR` itself (which Cargo sets for build
    /// scripts).
    ///
    /// The output directory is owned by [`compile()`](Self::compile): see its documentation for what it writes and
    /// deletes there.
    ///
    /// This overwrites any previously configured output directory.
    ///
    /// ```
    /// let config = piecemeal_build::ConfigBuilder::new()
    ///     .input_files(&["protos/orders.proto"])
    ///     .output_dir("src/generated");
    /// ```
    pub fn output_dir<P>(mut self, dir: P) -> Self
    where
        P: AsRef<Path>,
    {
        self.output_dir = Some(dir.as_ref().to_path_buf());
        self
    }

    /// Sets the output directory relative to Cargo's `OUT_DIR`.
    ///
    /// The provided path must be relative and will be joined with the `OUT_DIR`
    /// environment variable. This is useful to keep the code generated by several calls to [`compile`](Self::compile)
    /// apart, as each call needs its own output directory.
    ///
    /// This overwrites any previously configured output directory.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The `OUT_DIR` environment variable is not set ([`Error::OutDirNotSet`])
    /// - The provided path is absolute, or (on Windows) has a root or a drive prefix, so that it wouldn't stay inside
    ///   `OUT_DIR` ([`Error::AbsolutePathNotAllowed`])
    ///
    /// # Example
    ///
    /// ```no_run
    /// // build.rs
    /// fn main() -> Result<(), piecemeal_build::Error> {
    ///     piecemeal_build::ConfigBuilder::new()
    ///         .input_files(&["protos/orders.proto"])
    ///         .cargo_output_dir("orders")?
    ///         .compile()?;
    ///     piecemeal_build::ConfigBuilder::new()
    ///         .input_files(&["protos/billing.proto"])
    ///         .cargo_output_dir("billing")?
    ///         .compile()
    /// }
    /// ```
    ///
    /// and then, in the crate:
    ///
    /// ```ignore
    /// pub mod orders {
    ///     include!(concat!(env!("OUT_DIR"), "/orders/mod.rs"));
    /// }
    ///
    /// pub mod billing {
    ///     include!(concat!(env!("OUT_DIR"), "/billing/mod.rs"));
    /// }
    /// ```
    pub fn cargo_output_dir<P>(mut self, dir: P) -> Result<Self, Error>
    where
        P: AsRef<Path>,
    {
        let dir = dir.as_ref();

        // Not just `is_absolute`: on Windows, `\out` (rooted, no drive) and `C:out` (a drive, but relative) aren't
        // absolute either, but joining either onto `OUT_DIR` would replace it rather than extend it.
        if dir.has_root() || dir.components().any(|c| matches!(c, Component::Prefix(_))) {
            return Err(Error::AbsolutePathNotAllowed(dir.to_path_buf()));
        }

        let out_dir = std::env::var("OUT_DIR").map_err(|_| Error::OutDirNotSet)?;

        self.output_dir = Some(PathBuf::from(out_dir).join(dir));
        Ok(self)
    }

    /// Sets the include paths for resolving imports in `.proto` files.
    ///
    /// An import such as `import "common/money.proto";` is resolved by looking for `common/money.proto` in each
    /// include path, in order, then in the current directory, and finally relative to the directory of the importing
    /// file. This is the same as `protoc`'s `-I`/`--proto_path` option.
    ///
    /// This replaces any previously configured include paths.
    ///
    /// ```
    /// let config = piecemeal_build::ConfigBuilder::new()
    ///     .input_files(&["protos/shop/orders.proto"])
    ///     .include_paths(&["protos", "third_party/protos"]);
    /// ```
    pub fn include_paths<I>(mut self, paths: &[I]) -> Self
    where
        I: AsRef<Path>,
    {
        self.include_paths = paths.iter().map(|p| p.as_ref().to_path_buf()).collect();
        self
    }

    /// Sets the path used to reference the piecemeal crate in generated code.
    ///
    /// Defaults to `::piecemeal`, which works whenever `piecemeal` is a direct dependency of the crate the code is
    /// included in. Set it if `piecemeal` is only reachable through another path, such as when it is renamed in
    /// `Cargo.toml`, or re-exported by another crate (as in `::my_runtime::piecemeal`). The `piecemeal` crate itself
    /// uses `crate`, for the code generated for its documentation.
    ///
    /// ```
    /// let config = piecemeal_build::ConfigBuilder::new()
    ///     .input_files(&["protos/orders.proto"])
    ///     .crate_path("::my_runtime::piecemeal");
    /// ```
    pub fn crate_path(mut self, path: &str) -> Self {
        self.crate_path = path.to_string();
        self
    }

    /// Sets whether [`compile()`](Self::compile) prints `cargo:rerun-if-changed` instructions for the `.proto` files
    /// it reads (the input files, and every file they import, directly or indirectly), so that Cargo reruns the build
    /// script when one of them changes.
    ///
    /// Defaults to `true` when running in a build script (that is, when the `OUT_DIR` environment variable is set),
    /// and `false` otherwise.
    ///
    /// Note that once a build script prints any `rerun-if-changed` instruction, Cargo only reruns it when one of the
    /// listed files changes (or the build script itself is changed), rather than when any file in the package does.
    /// If the build script depends on other files, print `rerun-if-changed` instructions for them too.
    ///
    /// ```no_run
    /// // build.rs
    /// fn main() -> Result<(), piecemeal_build::Error> {
    ///     // The build script also reads this file, so Cargo must rerun it when it changes too.
    ///     println!("cargo:rerun-if-changed=protos/settings.toml");
    ///
    ///     piecemeal_build::ConfigBuilder::new()
    ///         .input_files(&["protos/orders.proto"])
    ///         .emit_rerun_if_changed(true)
    ///         .compile()
    /// }
    /// ```
    pub fn emit_rerun_if_changed(mut self, emit: bool) -> Self {
        self.emit_rerun_if_changed = Some(emit);
        self
    }

    /// Compiles the configured `.proto` files and generates builder code for them.
    ///
    /// The output directory gets a `mod.rs` file declaring a module for each package (or, for files without a
    /// package, each file), whose code is in `<module>.rs`, or `<module>/mod.rs` for modules with child modules.
    ///
    /// Each call to `compile` owns its output directory, so that it's left in the same state whatever it held
    /// before, and the generated code is the same, byte for byte, given the same inputs:
    ///
    /// - Every generated file (including every `mod.rs`) is written from scratch. An existing `mod.rs` that doesn't
    ///   start with piecemeal's generated-code header (and so was written by hand) is left alone, though.
    /// - Generated files from previous compilations that are no longer generated (because a `.proto` file or package
    ///   was removed or renamed) are deleted, along with any directories left empty. To know which files those are,
    ///   `compile` records the files it generates in a `.piecemeal-files` file in the output directory, and only
    ///   deletes files recorded there (and only if they still start with piecemeal's generated-code header).
    ///
    /// So code generated by separate calls to `compile` must be written to separate output directories. One output
    /// directory may be inside another (e.g. one call may write to `OUT_DIR`, and another to `OUT_DIR/other`), as long
    /// as the inner one isn't also the directory of a module generated for the outer one.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - No input files were configured
    /// - An input file does not exist
    /// - No output directory was configured, and the `OUT_DIR` environment variable is not set
    /// - The output directory, or a file in it, cannot be created, written, or deleted
    /// - There is an error parsing the input files or generating code
    ///
    /// See [`Error`] for the details of each. Problems with the `.proto` files are detected before anything is written
    /// to the output directory. If writing the output fails, the output directory may hold a mix of old and new
    /// generated files until the next successful compilation.
    ///
    /// # Example
    ///
    /// ```
    /// # fn main() -> Result<(), Box<dyn std::error::Error>> {
    /// # let dir = tempfile::tempdir()?;
    /// # let proto = dir.path().join("pets.proto");
    /// # let out_dir = dir.path().join("out");
    /// std::fs::write(
    ///     &proto,
    ///     "syntax = \"proto3\"; package pets.v1; message Pet { string name = 1; }",
    /// )?;
    ///
    /// piecemeal_build::ConfigBuilder::new()
    ///     .input_files(&[&proto])
    ///     .output_dir(&out_dir)
    ///     .compile()?;
    ///
    /// // The package `pets.v1` is the module `pets::v1`, declared by `pets/mod.rs` and written to `pets/v1.rs`.
    /// assert!(out_dir.join("mod.rs").is_file());
    /// assert!(out_dir.join("pets/mod.rs").is_file());
    /// assert!(out_dir.join("pets/v1.rs").is_file());
    /// # Ok(())
    /// # }
    /// ```
    pub fn compile(self) -> Result<(), Error> {
        let out_dir = std::env::var_os("OUT_DIR").map(PathBuf::from);
        let stdout = io::stdout();
        let mut stdout = stdout.lock();
        self.compile_with(out_dir.as_deref(), &mut stdout)?;
        stdout.flush()?;
        Ok(())
    }

    /// Implements [`compile`](Self::compile), with `out_dir` as the value of `OUT_DIR`, and printing Cargo
    /// instructions to `cargo`.
    fn compile_with(self, out_dir: Option<&Path>, cargo: &mut dyn Write) -> Result<(), Error> {
        // Validate input files
        if self.input_files.is_empty() {
            return Err(Error::NoInputFiles);
        }

        for input_file in &self.input_files {
            if !input_file.exists() {
                return Err(Error::InputFileDoesNotExist(input_file.clone()));
            }
        }

        // A file listed more than once (perhaps by different paths, e.g. `a.proto` and `./a.proto`) is only compiled
        // once.
        let mut input_files = self.input_files;
        let mut seen = BTreeSet::new();
        input_files
            .retain(|file| seen.insert(fs::canonicalize(file).unwrap_or_else(|_| file.clone())));
        let canonical_input_files: HashSet<PathBuf> = seen.into_iter().collect();

        // Validate and create output directory
        let output_dir = self
            .output_dir
            .or_else(|| out_dir.map(Path::to_path_buf))
            .ok_or(Error::NoOutputDirectory)?;
        let emit_rerun_if_changed = self.emit_rerun_if_changed.unwrap_or(out_dir.is_some());
        create_dir(&output_dir)?;

        // Prepare include paths, ensuring current directory is included
        let mut include_paths = self.include_paths;
        let default = PathBuf::from(".");
        if include_paths.is_empty() || !include_paths.contains(&default) {
            include_paths.push(default);
        }

        // Parse all input files without resolving types. Using is_import: true
        // skips resolve_types and sanity_checks so that MessageOrEnum(String)
        // references remain unresolved. This lets us merge descriptors that share
        // a module and then resolve types once against the combined message list.
        //
        // Descriptors are grouped by the Rust module generated for them (derived from the package, or from the file
        // name if there is no package), since each module is written to a single file. Files with the same package
        // share a module, as do packages that only differ in ways that are lost when converting them to module names
        // (e.g. `Foo.Bar` and `foo.bar`): types are resolved by their full `.proto` names, so merging them is safe, and
        // any generated names that collide are reported by `check_generated_names`. Files without a package each get
        // their own module, so two of them that map to the same module (e.g. `a/common.proto` and `b/common.proto`)
        // are an error.
        //
        // Ordered maps and sets are used throughout, so that the generated code doesn't depend on hash iteration order.
        let mut grouped: BTreeMap<String, (FileDescriptor, Vec<PathBuf>)> = BTreeMap::new();
        let mut no_package: Vec<FileDescriptor> = Vec::new();
        let mut dependencies: BTreeSet<PathBuf> = BTreeSet::new();

        // Each imported file is only read and parsed once, however many files import it.
        let mut imports = ImportContext::default();
        for input_file in input_files {
            let mut descriptor = FileDescriptor::try_from_input_file_internal(
                &input_file,
                &include_paths,
                true,
                &mut imports,
            )?;
            dependencies.extend(std::mem::take(&mut descriptor.dependencies));

            if descriptor.package.is_empty() {
                no_package.push(descriptor);
            } else {
                match grouped.entry(descriptor.module.clone()) {
                    Entry::Occupied(mut entry) => {
                        let (existing, sources) = entry.get_mut();
                        existing.messages.extend(descriptor.messages);
                        existing.enums.extend(descriptor.enums);
                        sources.push(descriptor.input_file);
                    }
                    Entry::Vacant(entry) => {
                        let sources = vec![descriptor.input_file.clone()];
                        entry.insert((descriptor, sources));
                    }
                }
            }
        }

        // Every file that was read is reported, even if no code is generated for it, as changing it may change the
        // generated code (e.g. by adding a message to a file that had none).
        if emit_rerun_if_changed {
            for path in &dependencies {
                print_rerun_if_changed(cargo, path)?;
            }
        }

        let mut file_modules: BTreeMap<&str, &Path> = BTreeMap::new();
        for descriptor in &no_package {
            let module = descriptor.module.as_str();
            let prefix = format!("{module}.");
            let conflict = if let Some((package, package_file)) = grouped
                .iter()
                .find(|(other, _)| *other == module || other.starts_with(&prefix))
                .map(|(_, (other, sources))| (&other.package, &sources[0]))
            {
                Some(format!(
                    "would be generated for both the file '{}' (which has no package) and the package '{package}' (in \
                     '{}')",
                    descriptor.input_file.display(),
                    package_file.display()
                ))
            } else {
                file_modules
                    .insert(module, &descriptor.input_file)
                    .map(|other| {
                        format!(
                            "would be generated for both the files '{}' and '{}' (which have no package)",
                            other.display(),
                            descriptor.input_file.display()
                        )
                    })
            };
            if let Some(conflict) = conflict {
                return Err(Error::GeneratedNameCollision {
                    module: String::new(),
                    name: module.to_string(),
                    conflict,
                });
            }
        }

        // For each module, the names of the modules generated for its child packages (whether or not the child
        // package itself has definitions, e.g. `a.b` for `a.b.c`). These share a namespace with the module's own items.
        let mut child_modules: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for module in grouped.keys() {
            let segments: Vec<&str> = module.split('.').collect();
            for i in 1..segments.len() {
                let parent = segments[..i].join(".");
                if !grouped.contains_key(&parent) {
                    continue;
                }
                let modules = child_modules.entry(parent).or_default();
                if !modules.iter().any(|m| m == segments[i]) {
                    modules.push(segments[i].to_string());
                }
            }
        }

        // Resolve types and generate the code for each (possibly merged) descriptor.
        let mut tree = ModuleTree::default();
        let descriptors = grouped.into_values().chain(no_package.into_iter().map(|d| {
            let sources = vec![d.input_file.clone()];
            (d, sources)
        }));
        for (mut descriptor, sources) in descriptors {
            descriptor.resolve_types()?;
            descriptor.check_imported_types_are_generated(&canonical_input_files)?;
            // Re-apply syntax-specific defaults (e.g. proto3 implicit packing of
            // repeated scalar fields) now that types are resolved. During parsing
            // these files went through with is_import: true, so set_defaults() ran
            // before resolution and had to skip fields whose type was still an
            // unresolved message-or-enum reference (e.g. repeated enums). Defaults
            // are applied per message using the syntax of the file that defined it,
            // so merging proto2 and proto3 files into one package is safe.
            descriptor.set_defaults()?;
            descriptor.sanity_checks()?;
            // Names are only converted to their generated form after validation, so that validation sees the names as
            // written in the `.proto` files.
            descriptor.sanitize_names();
            descriptor.check_generated_names(
                child_modules
                    .get(&descriptor.module)
                    .map_or(&[][..], Vec::as_slice),
            )?;

            let source_names = sources
                .iter()
                .map(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .ok_or_else(|| Error::InvalidFileName(path.clone()))
                })
                .collect::<Result<Vec<_>, _>>()?;
            if let Some(code) = descriptor.generate(&source_names, &self.crate_path)? {
                // The description is written into a doc comment, so it mustn't break out of it.
                let description = if descriptor.package.is_empty() {
                    format!(
                        "the file `{}`",
                        comments::sanitize(source_names[0])
                            .replace('`', "")
                            .replace('\n', " ")
                    )
                } else {
                    format!("the package `{}`", descriptor.package)
                };
                tree.add(&descriptor.module, &descriptor.package, description, code);
            }
        }

        let files = tree.into_files();
        write_files(&output_dir, &files)?;
        prune_stale_files(&output_dir, &files)?;
        write_manifest(&output_dir, &files)?;

        Ok(())
    }
}

/// Prints a `cargo:rerun-if-changed` instruction for `path`.
fn print_rerun_if_changed(cargo: &mut dyn Write, path: &Path) -> Result<(), Error> {
    let path = path.display().to_string();
    // Cargo instructions are line-based, so paths with line breaks can't be reported (and must not be printed, as the
    // rest of the line would be read as another instruction).
    if !path.contains(['\n', '\r']) {
        writeln!(cargo, "cargo:rerun-if-changed={path}")?;
    }
    Ok(())
}

/// A generated file, keyed by its path relative to the output directory.
#[derive(Debug)]
struct OutputFile {
    contents: String,
    /// Whether the file only declares modules, rather than holding generated code for a module. Such `mod.rs` files
    /// are not overwritten if they were written by hand.
    index_only: bool,
}

/// The modules for which code is generated, and the modules containing them.
#[derive(Debug, Default)]
struct ModuleTree {
    /// For each module with generated code (by dotted module path), its code.
    code: BTreeMap<String, String>,
    /// For each module that has child modules (by dotted module path, with `""` for the root of the output
    /// directory), the names of its children.
    children: BTreeMap<String, BTreeSet<String>>,
    /// For each module, a description of what it's generated for, used in its docs.
    descriptions: BTreeMap<String, String>,
}

impl ModuleTree {
    /// Adds the code generated for `module`, for the package `package` (which is empty for a file with no package).
    fn add(&mut self, module: &str, package: &str, description: String, code: String) {
        let segments: Vec<&str> = module.split('.').collect();
        let package_segments: Vec<&str> = package.split('.').collect();
        for i in 0..segments.len() {
            let parent = segments[..i].join(".");
            self.children
                .entry(parent)
                .or_default()
                .insert(segments[i].to_string());

            // Modules that only contain other modules are described by the packages they hold. The segments of a
            // package and its module correspond one to one.
            if i + 1 < segments.len() && package_segments.len() == segments.len() {
                let prefix = package_segments[..=i].join(".");
                self.descriptions
                    .entry(segments[..=i].join("."))
                    .or_insert_with(|| format!("the packages in `{prefix}`"));
            }
        }
        self.descriptions.insert(module.to_string(), description);
        self.code.insert(module.to_string(), code);
    }

    /// Returns the files to write for these modules, keyed by their paths relative to the output directory.
    ///
    /// A module is written to `<module>.rs`, unless it has children, in which case it is written to `<module>/mod.rs`
    /// (so as not to conflict with the directory holding the children), followed by the declarations of its children.
    /// The root `mod.rs` is always written, even if no code was generated, so that it can always be included.
    fn into_files(mut self) -> BTreeMap<PathBuf, OutputFile> {
        let _ = self.children.entry(String::new()).or_default();

        let mut files = BTreeMap::new();
        for (module, code) in &self.code {
            if !self.children.contains_key(module) {
                let mut path: PathBuf = module.split('.').collect();
                path.set_extension("rs");
                files.insert(
                    path,
                    OutputFile {
                        contents: code.clone(),
                        index_only: false,
                    },
                );
            }
        }
        for (module, children) in &self.children {
            let (mut contents, index_only) = match self.code.get(module) {
                Some(code) => (code.clone(), false),
                None => (
                    format!(
                        "{MAGIC_HEADER}\n// Generated by piecemeal-build. Do not modify directly.\n"
                    ),
                    true,
                ),
            };
            for child in children {
                let child_module = if module.is_empty() {
                    child.clone()
                } else {
                    format!("{module}.{child}")
                };
                let description = self
                    .descriptions
                    .get(&child_module)
                    .map_or("Protocol Buffers definitions", String::as_str);
                contents.push('\n');
                contents.push_str(&format!(
                    "/// Code generated by piecemeal-build for {description}.\n"
                ));
                contents.push_str("#[allow(unknown_lints)]\n");
                // Formatted as `rustfmt` would format it, as `mod.rs` files can't opt out of formatting (they may be
                // included with `include!`, where inner attributes aren't allowed).
                contents.push_str(&format!(
                    "#[allow(\n    {}\n)]\n",
                    GENERATED_CODE_ALLOWED_LINTS.join(",\n    ")
                ));
                contents.push_str(&format!("pub mod {child};\n"));
            }
            let path: PathBuf = module
                .split('.')
                .filter(|s| !s.is_empty())
                .chain(["mod.rs"])
                .collect();
            files.insert(
                path,
                OutputFile {
                    contents,
                    index_only,
                },
            );
        }
        files
    }
}

/// Creates the directory `path` (and any missing parents), if it doesn't exist.
fn create_dir(path: &Path) -> Result<(), Error> {
    if path.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(path).map_err(|source| Error::CreateOutputDirectory {
        path: path.to_path_buf(),
        source,
    })
}

/// Returns `true` if the file at `path` is a generated file, which starts with [`MAGIC_HEADER`].
fn is_generated_file(path: &Path) -> bool {
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut first_line = String::new();
    // Files that can't be read, or don't start with valid UTF-8, aren't generated files.
    if BufReader::new(file).read_line(&mut first_line).is_err() {
        return false;
    }
    first_line.trim_end_matches(['\r', '\n']) == MAGIC_HEADER
}

/// Writes `files` to `output_dir`.
///
/// Files whose contents haven't changed aren't rewritten, so that their modification times (which Cargo uses to decide
/// what needs rebuilding) are preserved.
fn write_files(output_dir: &Path, files: &BTreeMap<PathBuf, OutputFile>) -> Result<(), Error> {
    for (relative, file) in files {
        let path = output_dir.join(relative);
        if let Some(parent) = path.parent() {
            create_dir(parent)?;
        }
        if path.exists() {
            if file.index_only && !is_generated_file(&path) {
                continue;
            }
            if fs::read(&path).is_ok_and(|existing| existing == file.contents.as_bytes()) {
                continue;
            }
        }
        fs::write(&path, &file.contents).map_err(|source| Error::CreateOutputFile {
            path: path.clone(),
            source,
        })?;
    }
    Ok(())
}

/// The name of the file, in the output directory, listing the files generated there (by their paths relative to the
/// output directory, with `/` separators), so that the next compilation knows which files it may delete.
const MANIFEST_FILE: &str = ".piecemeal-files";

/// The first line of [`MANIFEST_FILE`].
const MANIFEST_HEADER: &str = "# The files generated here by piecemeal-build, which deletes them once they're no longer generated.";

/// Returns the path of `relative` (a path relative to the output directory) as recorded in [`MANIFEST_FILE`].
fn manifest_entry(relative: &Path) -> String {
    relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Parses an entry of [`MANIFEST_FILE`] back into a relative path, if it's one that could have been generated: a path
/// to a `.rs` file made only of normal components (so that a modified manifest can't point outside the output
/// directory).
fn parse_manifest_entry(entry: &str) -> Option<PathBuf> {
    let valid = entry.ends_with(".rs")
        && entry.split('/').all(|segment| {
            !segment.is_empty()
                && segment != "."
                && segment != ".."
                && !segment.contains(['\\', ':'])
        });
    valid.then(|| entry.split('/').collect())
}

/// Writes [`MANIFEST_FILE`], listing `files`, to `output_dir` (unless it already lists them).
fn write_manifest(output_dir: &Path, files: &BTreeMap<PathBuf, OutputFile>) -> Result<(), Error> {
    let mut contents = format!("{MANIFEST_HEADER}\n");
    for relative in files.keys() {
        contents.push_str(&manifest_entry(relative));
        contents.push('\n');
    }
    let path = output_dir.join(MANIFEST_FILE);
    if fs::read(&path).is_ok_and(|existing| existing == contents.as_bytes()) {
        return Ok(());
    }
    fs::write(&path, contents).map_err(|source| Error::CreateOutputFile { path, source })
}

/// Deletes the files that [`MANIFEST_FILE`] in `output_dir` lists (and so were generated by the previous compilation)
/// but aren't in `files`, and any directories that are left empty by doing so.
///
/// Files that no longer start with [`MAGIC_HEADER`] (and so were replaced by hand-written ones) are kept, and symbolic
/// links are never followed. Files that the manifest doesn't list, such as those generated by another compilation
/// into a subdirectory, are never deleted.
fn prune_stale_files(
    output_dir: &Path,
    files: &BTreeMap<PathBuf, OutputFile>,
) -> Result<(), Error> {
    let manifest = match fs::read_to_string(output_dir.join(MANIFEST_FILE)) {
        Ok(manifest) => manifest,
        // Nothing was generated here before (or nothing that can be identified).
        Err(_) => return Ok(()),
    };
    if manifest.lines().next() != Some(MANIFEST_HEADER) {
        return Ok(());
    }

    let stale: BTreeSet<PathBuf> = manifest
        .lines()
        .skip(1)
        .filter_map(parse_manifest_entry)
        .filter(|relative| !files.contains_key(relative))
        .collect();
    for relative in &stale {
        // The file, and every directory between it and the output directory, must not be a symbolic link.
        let mut path = output_dir.to_path_buf();
        let mut is_real = true;
        for component in relative.components() {
            path.push(component);
            is_real &= fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_symlink());
        }
        if !is_real || !path.is_file() || !is_generated_file(&path) {
            continue;
        }
        fs::remove_file(&path).map_err(|source| Error::PruneStaleOutput {
            path: path.clone(),
            source,
        })?;

        // Remove the directories left empty, up to (but not including) the output directory.
        let mut dir = relative.parent();
        while let Some(relative_dir) = dir.filter(|d| !d.as_os_str().is_empty()) {
            let path = output_dir.join(relative_dir);
            let is_empty = fs::read_dir(&path).is_ok_and(|mut entries| entries.next().is_none());
            if !is_empty {
                break;
            }
            fs::remove_dir(&path).map_err(|source| Error::PruneStaleOutput { path, source })?;
            dir = relative_dir.parent();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_cargo_output_dir_rejects_paths_that_would_leave_out_dir() {
        // Rejected before `OUT_DIR` is read, so this doesn't depend on the environment.
        let mut paths = vec!["/absolute/path"];
        if cfg!(windows) {
            // Rooted without a drive, a drive without a root, and fully absolute: joining any of them onto `OUT_DIR`
            // replaces it.
            paths.extend([
                r"\rooted",
                r"C:relative",
                r"C:\absolute",
                r"\\server\share\dir",
            ]);
        }
        for path in paths {
            let result = ConfigBuilder::new().cargo_output_dir(path);
            assert!(
                matches!(result, Err(Error::AbsolutePathNotAllowed(ref p)) if p == Path::new(path)),
                "{path}: expected AbsolutePathNotAllowed, got {result:?}"
            );
        }
    }

    #[test]
    fn test_compile_no_input_files() {
        let temp = tempdir().unwrap();
        let result = ConfigBuilder::new()
            .output_dir(temp.path())
            .include_paths(&["./"])
            .compile();
        assert!(matches!(result, Err(Error::NoInputFiles)));
    }

    #[test]
    fn test_compile_input_file_does_not_exist() {
        let temp = tempdir().unwrap();
        let result = ConfigBuilder::new()
            .input_files(&["nonexistent.proto"])
            .output_dir(temp.path())
            .include_paths(&["./"])
            .compile();
        assert!(matches!(result, Err(Error::InputFileDoesNotExist(_))));
    }

    #[test]
    fn test_compile_reports_parse_error_location() {
        let temp = tempdir().unwrap();
        let proto_path = temp.path().join("broken.proto");
        fs::write(
            &proto_path,
            "syntax = \"proto3\";\n\nmessage Broken {\n  string name = 1\n}\n",
        )
        .unwrap();

        let err = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .output_dir(temp.path().join("out"))
            .include_paths(&[temp.path()])
            .compile()
            .unwrap_err();
        match &err {
            Error::Parse {
                file,
                line,
                column,
                message,
            } => {
                assert_eq!(file, &proto_path);
                assert_eq!((*line, *column), (5, 1));
                assert_eq!(message, "expected `;`, found `}`");
            }
            other => panic!("expected a parse error, got: {other}"),
        }
        assert_eq!(
            err.to_string(),
            format!("{}:5:1: expected `;`, found `}}`", proto_path.display())
        );
    }

    #[test]
    fn test_compile_reports_parse_error_in_imported_file() {
        let temp = tempdir().unwrap();
        let main = temp.path().join("main.proto");
        let dep = temp.path().join("dep.proto");
        fs::write(
            &main,
            "syntax = \"proto3\";\nimport \"dep.proto\";\nmessage Main { int32 a = 1; }\n",
        )
        .unwrap();
        fs::write(&dep, "syntax = \"proto3\";\nenum Dep {\n  ZERO = 0\n}\n").unwrap();

        let err = ConfigBuilder::new()
            .input_files(&[&main])
            .output_dir(temp.path().join("out"))
            .include_paths(&[temp.path()])
            .compile()
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::Parse { ref file, line: 4, column: 1, .. } if file.ends_with("dep.proto")
            ),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_compile_import_not_found() {
        let temp = tempdir().unwrap();
        let main = temp.path().join("main.proto");
        fs::write(
            &main,
            "syntax = \"proto3\";\nimport \"missing.proto\";\nmessage Main { int32 a = 1; }\n",
        )
        .unwrap();

        let err = ConfigBuilder::new()
            .input_files(&[&main])
            .output_dir(temp.path().join("out"))
            .include_paths(&[temp.path()])
            .compile()
            .unwrap_err();
        assert!(
            matches!(
                err,
                Error::ImportNotFound { ref import, ref file }
                    if import == Path::new("missing.proto") && file == &main
            ),
            "unexpected error: {err}"
        );
    }

    /// Writes the given `(file name, contents)` pairs into `dir`, and compiles the files named in `inputs`.
    fn compile_files_in(dir: &Path, files: &[(&str, &str)], inputs: &[&str]) -> Result<(), Error> {
        for (name, contents) in files {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        let inputs: Vec<PathBuf> = inputs.iter().map(|name| dir.join(name)).collect();
        ConfigBuilder::new()
            .input_files(&inputs)
            .output_dir(dir.join("out"))
            .include_paths(&[dir])
            .compile()
    }

    #[test]
    fn test_compile_file_importing_itself_is_an_error() {
        let temp = tempdir().unwrap();
        let err = compile_files_in(
            temp.path(),
            &[(
                "b.proto",
                "syntax = \"proto3\";\npackage b;\nimport \"b.proto\";\nmessage B { int32 x = 1; }\n",
            )],
            &["b.proto"],
        )
        .unwrap_err();
        let b = temp.path().join("b.proto");
        match &err {
            Error::ImportCycle {
                import,
                file,
                cycle,
            } => {
                assert_eq!(import, Path::new("b.proto"));
                assert_eq!(file, &b);
                assert_eq!(cycle.len(), 2);
                assert!(cycle.iter().all(|path| path.ends_with("b.proto")));
            }
            other => panic!("expected an import cycle, got: {other}"),
        }
        assert!(err.to_string().contains("creates an import cycle"), "{err}");
    }

    #[test]
    fn test_compile_import_cycle_is_an_error() {
        let temp = tempdir().unwrap();
        let err = compile_files_in(
            temp.path(),
            &[
                (
                    "a.proto",
                    "syntax = \"proto3\";\npackage a;\nimport \"b.proto\";\nmessage A { int32 x = 1; }\n",
                ),
                (
                    "b.proto",
                    "syntax = \"proto3\";\npackage b;\nimport \"c.proto\";\nmessage B { int32 x = 1; }\n",
                ),
                (
                    "c.proto",
                    "syntax = \"proto3\";\npackage c;\nimport \"a.proto\";\nmessage C { int32 x = 1; }\n",
                ),
            ],
            &["a.proto", "b.proto", "c.proto"],
        )
        .unwrap_err();
        match &err {
            Error::ImportCycle {
                import,
                file,
                cycle,
            } => {
                assert_eq!(import, Path::new("a.proto"));
                assert!(file.ends_with("c.proto"));
                let names: Vec<_> = cycle
                    .iter()
                    .map(|path| path.file_name().unwrap().to_str().unwrap())
                    .collect();
                assert_eq!(names, ["a.proto", "b.proto", "c.proto", "a.proto"]);
            }
            other => panic!("expected an import cycle, got: {other}"),
        }
    }

    #[test]
    fn test_compile_diamond_imports_are_loaded_and_merged_once() {
        // A lattice of files, each level importing both files of the level below: without caching and merging each
        // file once, the work (and the number of merged definitions) doubles with each level.
        const LEVELS: usize = 24;
        let temp = tempdir().unwrap();
        let mut files = vec![(
            "l0a.proto".to_string(),
            "syntax = \"proto3\";\npackage l0;\nmessage Base { int32 x = 1; }\n".to_string(),
        )];
        for level in 1..=LEVELS {
            for side in ["a", "b"] {
                let below = level - 1;
                let imports = if below == 0 {
                    "import \"l0a.proto\";\n".to_string()
                } else {
                    format!("import \"l{below}a.proto\";\nimport \"l{below}b.proto\";\n")
                };
                files.push((
                    format!("l{level}{side}.proto"),
                    format!(
                        "syntax = \"proto3\";\npackage l{level}{side};\n{imports}message M {{ l0.Base base = 1; }}\n"
                    ),
                ));
            }
        }
        files.push((
            "top.proto".to_string(),
            format!(
                "syntax = \"proto3\";\npackage top;\nimport \"l{LEVELS}a.proto\";\nimport \"l{LEVELS}b.proto\";\n\
                 message Top {{ l0.Base base = 1; l{LEVELS}a.M m = 2; }}\n"
            ),
        ));
        let files_ref: Vec<(&str, &str)> = files
            .iter()
            .map(|(name, contents)| (name.as_str(), contents.as_str()))
            .collect();
        compile_files_in(
            temp.path(),
            &files_ref,
            &["top.proto", "l0a.proto", &format!("l{LEVELS}a.proto")],
        )
        .unwrap();
        assert!(temp.path().join("out/top.rs").exists());

        // Each file's definitions are merged into an importing file once.
        let mut imports = ImportContext::default();
        let descriptor = FileDescriptor::try_from_input_file_internal(
            &temp.path().join("top.proto"),
            &[temp.path().to_path_buf()],
            true,
            &mut imports,
        )
        .unwrap();
        assert_eq!(descriptor.messages.len(), 2 * LEVELS + 2);
        let dependencies: BTreeSet<_> = descriptor.dependencies.iter().collect();
        assert_eq!(dependencies.len(), descriptor.dependencies.len());
        assert_eq!(dependencies.len(), 2 * LEVELS + 2);
    }

    #[test]
    fn test_compile_type_from_imported_file_that_is_not_an_input_is_an_error() {
        let temp = tempdir().unwrap();
        let files = [
            (
                "common/money.proto",
                "syntax = \"proto3\";\npackage acme.common;\nmessage Money { int64 units = 1; }\n\
                 enum Currency { USD = 0; }\n",
            ),
            (
                "shop/order.proto",
                "syntax = \"proto3\";\npackage acme.shop;\nimport \"common/money.proto\";\n\
                 message Order {\n  acme.common.Money total = 1;\n}\n",
            ),
            (
                "shop/enum_only.proto",
                "syntax = \"proto3\";\npackage acme.shop;\nimport \"common/money.proto\";\n\
                 message Price {\n  map<string, acme.common.Currency> currencies = 1;\n}\n",
            ),
        ];
        let err = compile_files_in(temp.path(), &files, &["shop/order.proto"]).unwrap_err();
        match &err {
            Error::MissingInputFile {
                file,
                line,
                column,
                field,
                name,
                defined_in,
            } => {
                assert!(file.ends_with("shop/order.proto"));
                assert_eq!((*line, *column), (5, 3));
                assert_eq!(field, "acme.shop.Order.total");
                assert_eq!(name, "acme.common.Money");
                assert!(defined_in.ends_with("common/money.proto"));
            }
            other => panic!("expected a missing input file error, got: {other}"),
        }
        assert!(
            err.to_string().contains("add it to the input files"),
            "{err}"
        );

        // Enums (including as map values) are checked too.
        let err = compile_files_in(temp.path(), &files, &["shop/enum_only.proto"]).unwrap_err();
        assert!(
            matches!(&err, Error::MissingInputFile { name, .. } if name == "acme.common.Currency"),
            "unexpected error: {err}"
        );

        // Listing the imported file fixes it, as does importing it without using its types.
        compile_files_in(
            temp.path(),
            &files,
            &[
                "shop/order.proto",
                "shop/enum_only.proto",
                "common/money.proto",
            ],
        )
        .unwrap();
        compile_files_in(
            temp.path(),
            &[(
                "unused.proto",
                "syntax = \"proto3\";\npackage unused;\nimport \"common/money.proto\";\n\
                 message Unused { int32 x = 1; }\n",
            )],
            &["unused.proto"],
        )
        .unwrap();
    }

    #[test]
    fn test_compile_output_directory_error_has_source() {
        use std::error::Error as _;

        let temp = tempdir().unwrap();
        let proto_path = temp.path().join("test.proto");
        fs::write(&proto_path, "syntax = \"proto3\";\nmessage Empty {}\n").unwrap();
        // A regular file where the output directory should be.
        let blocker = temp.path().join("blocker");
        fs::write(&blocker, "").unwrap();

        let err = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .output_dir(blocker.join("out"))
            .include_paths(&[temp.path()])
            .compile()
            .unwrap_err();
        assert!(
            matches!(err, Error::CreateOutputDirectory { ref path, .. } if path == &blocker.join("out")),
            "unexpected error: {err}"
        );
        assert!(err.source().is_some());
    }

    #[cfg(unix)]
    #[test]
    fn test_compile_non_utf8_file_name_is_an_error() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        let temp = tempdir().unwrap();
        // No package, so the module name would be derived from the (non-UTF-8) file name.
        let proto_path = temp.path().join(OsStr::from_bytes(b"bad\xff.proto"));
        // Some filesystems (e.g. APFS on macOS) only allow UTF-8 file names, so there's nothing to test there.
        if let Err(e) = fs::write(&proto_path, "syntax = \"proto3\";\nmessage Empty {}\n") {
            eprintln!("skipping: this filesystem doesn't allow non-UTF-8 file names ({e})");
            return;
        }

        let err = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .output_dir(temp.path().join("out"))
            .include_paths(&[temp.path()])
            .compile()
            .unwrap_err();
        assert!(
            matches!(err, Error::InvalidFileName(ref path) if path == &proto_path),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_compile_no_output_directory() {
        let temp = tempdir().unwrap();
        let proto_path = temp.path().join("test.proto");
        fs::write(&proto_path, "syntax = \"proto3\";\nmessage Empty {}\n").unwrap();

        // Outside of a build script (where `OUT_DIR` isn't set).
        let result = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .include_paths(&[temp.path()])
            .compile_with(None, &mut io::sink());
        assert!(matches!(result, Err(Error::NoOutputDirectory)));
    }

    #[test]
    fn test_compile_creates_output_directory() {
        let temp = tempdir().unwrap();
        let proto_path = temp.path().join("test.proto");
        fs::write(&proto_path, "syntax = \"proto3\";\nmessage Empty {}\n").unwrap();

        let output_dir = temp.path().join("nested").join("output");
        assert!(!output_dir.exists());

        let result = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile();
        assert!(result.is_ok());
        assert!(output_dir.exists());
    }

    #[test]
    fn test_compile_with_existing_output_directory() {
        let temp = tempdir().unwrap();
        let proto_path = temp.path().join("test.proto");
        fs::write(&proto_path, "syntax = \"proto3\";\nmessage Empty {}\n").unwrap();

        let output_dir = temp.path().join("output");
        fs::create_dir(&output_dir).unwrap();

        let result = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile();
        assert!(result.is_ok());
    }

    #[test]
    fn test_compile_success() {
        let temp = tempdir().unwrap();
        let proto_content = r#"syntax = "proto3";
package test;
message TestMessage {
    string name = 1;
    int32 value = 2;
}
"#;
        let proto_path = temp.path().join("test.proto");
        fs::write(&proto_path, proto_content).unwrap();

        let output_dir = temp.path().join("output");
        let result = ConfigBuilder::new()
            .input_files(&[&proto_path])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile();
        assert!(result.is_ok());

        // Verify output file was created
        let output_file = output_dir.join("test.rs");
        assert!(output_file.exists());
    }

    #[test]
    fn test_compile_multiple_files() {
        let temp = tempdir().unwrap();

        let proto1 = temp.path().join("first.proto");
        fs::write(
            &proto1,
            "syntax = \"proto3\";\npackage first;\nmessage First {}\n",
        )
        .unwrap();

        let proto2 = temp.path().join("second.proto");
        fs::write(
            &proto2,
            "syntax = \"proto3\";\npackage second;\nmessage Second {}\n",
        )
        .unwrap();

        let output_dir = temp.path().join("output");
        let result = ConfigBuilder::new()
            .input_files(&[&proto1, &proto2])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile();
        assert!(result.is_ok());

        assert!(output_dir.join("first.rs").exists());
        assert!(output_dir.join("second.rs").exists());
    }

    #[test]
    fn test_compile_multiple_files_same_package() {
        let temp = tempdir().unwrap();

        let proto1 = temp.path().join("messages.proto");
        fs::write(
            &proto1,
            "syntax = \"proto3\";\npackage shared;\nmessage First { string name = 1; }\n",
        )
        .unwrap();

        let proto2 = temp.path().join("more_messages.proto");
        fs::write(
            &proto2,
            "syntax = \"proto3\";\npackage shared;\nmessage Second { int32 value = 1; }\n",
        )
        .unwrap();

        let output_dir = temp.path().join("output");
        ConfigBuilder::new()
            .input_files(&[&proto1, &proto2])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile()
            .unwrap();

        let content = fs::read_to_string(output_dir.join("shared.rs")).unwrap();
        assert!(
            content.contains("pub struct FirstBuilder"),
            "First message missing from output"
        );
        assert!(
            content.contains("pub struct SecondBuilder"),
            "Second message missing from output"
        );
    }

    #[test]
    fn test_compile_mixed_syntax_package_packing_is_per_file() {
        // Regression test: files sharing a package are merged into one descriptor, but
        // implicit packing must follow each file's own syntax regardless of input order.
        for proto2_first in [true, false] {
            let temp = tempdir().unwrap();

            let proto2 = temp.path().join("p2.proto");
            fs::write(
                &proto2,
                "syntax = \"proto2\";\n\
                 package mixed;\n\
                 message Two { repeated int32 values = 1; }\n",
            )
            .unwrap();
            let proto3 = temp.path().join("p3.proto");
            fs::write(
                &proto3,
                "syntax = \"proto3\";\n\
                 package mixed;\n\
                 message Three {\n\
                 \x20 message Inner { repeated int32 values = 1; }\n\
                 \x20 map<string, Inner> inners = 1;\n\
                 \x20 repeated Kind kinds = 2;\n\
                 }\n\
                 enum Kind { KIND_UNSPECIFIED = 0; }\n",
            )
            .unwrap();

            let inputs = if proto2_first {
                [&proto2, &proto3]
            } else {
                [&proto3, &proto2]
            };
            let output_dir = temp.path().join("output");
            ConfigBuilder::new()
                .input_files(&inputs)
                .output_dir(&output_dir)
                .include_paths(&[temp.path()])
                .compile()
                .unwrap();

            let content = fs::read_to_string(output_dir.join("mixed.rs")).unwrap();
            let builder_body = |name: &str| {
                let start = content
                    .find(&format!(
                        "impl<'w, S: ::piecemeal::__private::ScratchBuffer> self::{name}<'w, S>"
                    ))
                    .unwrap_or_else(|| panic!("{name} impl missing:\n{content}"));
                let end = content[start..].find("\n}\n").unwrap() + start;
                &content[start..end]
            };

            let two = builder_body("TwoBuilder");
            assert!(
                two.contains("write_repeated(self.writer, 1, false,"),
                "proto2 repeated scalar must stay unpacked (proto2_first={proto2_first}):\n{two}"
            );
            let inner = builder_body("InnerBuilder");
            assert!(
                inner.contains("write_repeated(self.writer, 1, true,"),
                "proto3 map-value message must be packed (proto2_first={proto2_first}):\n{inner}"
            );
            let three = builder_body("ThreeBuilder");
            assert!(
                three.contains("write_repeated(self.writer, 2, true,"),
                "proto3 repeated enum must be packed (proto2_first={proto2_first}):\n{three}"
            );
        }
    }

    #[test]
    fn test_compile_nested_message_repeated_scalar_is_packed() {
        // Regression test: proto3 implicitly packs repeated scalar fields. This must
        // apply to nested messages as well as top-level ones. Because ConfigBuilder
        // parses every file with is_import: true, packing must be (re)applied after
        // type resolution or the nested-message BFS never descends into Inner.
        let temp = tempdir().unwrap();

        let proto = temp.path().join("nested.proto");
        fs::write(
            &proto,
            "syntax = \"proto3\";\n\
             message Outer {\n\
             \x20 message Inner { repeated int32 values = 1; }\n\
             \x20 Inner inner = 1;\n\
             }\n",
        )
        .unwrap();

        let output_dir = temp.path().join("output");
        ConfigBuilder::new()
            .input_files(&[&proto])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile()
            .unwrap();

        let content = fs::read_to_string(output_dir.join("nested.rs")).unwrap();
        assert!(
            content.contains("write_repeated(self.writer, 1, true,"),
            "nested repeated scalar field should be packed, got:\n{content}"
        );
    }

    /// Compiles the given `(file name, contents)` pairs into a temporary directory.
    fn compile_protos(files: &[(&str, &str)]) -> Result<tempfile::TempDir, Error> {
        let temp = tempdir().unwrap();
        let inputs: Vec<PathBuf> = files
            .iter()
            .map(|(name, contents)| {
                let path = temp.path().join(name);
                fs::write(&path, contents).unwrap();
                path
            })
            .collect();
        ConfigBuilder::new()
            .input_files(&inputs)
            .output_dir(temp.path().join("output"))
            .include_paths(&[temp.path()])
            .compile()
            .map(|()| temp)
    }

    #[test]
    fn test_compile_files_without_definitions_generate_no_code() {
        let temp = compile_protos(&[
            (
                "types.proto",
                "syntax = \"proto3\";\npackage types;\nmessage Req {}\nmessage Resp {}\n",
            ),
            (
                "service.proto",
                "syntax = \"proto3\";\npackage service;\nimport \"types.proto\";\n\
                 option java_package = \"x\";\n\
                 service S { rpc F (types.Req) returns (stream .types.Resp); }\n",
            ),
            (
                "reexport.proto",
                "syntax = \"proto3\";\nimport public \"types.proto\";\n",
            ),
            ("empty.proto", ""),
        ])
        .unwrap();
        let output = temp.path().join("output");
        let mut generated: Vec<_> = fs::read_dir(&output)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        generated.sort();
        assert_eq!(generated, [MANIFEST_FILE, "mod.rs", "types.rs"]);
        assert_eq!(
            fs::read_to_string(output.join("mod.rs"))
                .unwrap()
                .matches("pub mod ")
                .count(),
            1
        );
    }

    #[test]
    fn test_compile_reports_unsupported_features() {
        let err = compile_protos(&[(
            "edition.proto",
            "// An editions file.\nedition = \"2023\";\nmessage A {}\n",
        )])
        .unwrap_err();
        assert!(
            matches!(err, Error::Unsupported { ref file, line: 2, column: 1, .. } if file.ends_with("edition.proto")),
            "unexpected error: {err}"
        );
        assert!(
            err.to_string()
                .contains("unsupported: editions are not supported"),
            "{err}"
        );
    }

    #[test]
    fn test_compile_validates_names_as_written() {
        // `fooBar` is generated as `foo_bar`, but must not be checked against the reserved name "foo_bar".
        let temp = compile_protos(&[(
            "reserved.proto",
            "syntax = \"proto2\";\n\
             message Outer {\n\
             \x20 message Inner { reserved \"foo_bar\"; optional int32 fooBar = 1; }\n\
             \x20 optional Inner i = 1;\n\
             }\n",
        )])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/reserved.rs")).unwrap();
        assert!(content.contains("pub fn foo_bar(&mut self"));
    }

    #[test]
    fn test_compile_rejects_fields_with_colliding_generated_names() {
        for proto in [
            // Distinct field names that are both generated as `foo_bar`.
            "syntax = \"proto2\";\nmessage M { optional int32 fooBar = 1; optional int32 foo_bar = 2; }\n",
            // Same, but inside a oneof.
            "syntax = \"proto2\";\nmessage M { oneof o { int32 fooBar = 1; int32 foo_bar = 2; } }\n",
            // A repeated message field `items` gets an `add_items` method.
            "syntax = \"proto2\";\nmessage I {}\nmessage M { repeated I items = 1; optional int32 add_items = 2; }\n",
        ] {
            let err = compile_protos(&[("names.proto", proto)]).unwrap_err();
            assert!(
                matches!(err, Error::GeneratedNameCollision { .. }),
                "unexpected error for {proto:?}: {err}"
            );
        }
    }

    #[test]
    fn test_compile_escapes_builder_methods_and_underscore() {
        let temp = compile_protos(&[(
            "methods.proto",
            "syntax = \"proto3\";\n\
             message M { int32 new = 1; int32 finish = 2; int32 finish_length_delimited = 3; int32 _ = 4;\n\
             int32 gen = 6; int32 async = 7;\n\
             oneof o { int32 x = 5; } }\n\
             message N { oneof new { int32 a = 1; } }\n\
             message P { oneof o { int32 new = 1; } }\n",
        )])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/methods.rs")).unwrap();
        assert!(
            content.contains("pub fn new_(&mut self, value: i32)"),
            "{content}"
        );
        assert!(content.contains("pub fn finish_(&mut self, value: i32)"));
        assert!(content.contains("pub fn finish_length_delimited_(&mut self, value: i32)"));
        assert!(content.contains("pub fn __(&mut self, value: i32)"));
        assert!(content.contains("pub fn r#gen(&mut self, value: i32)"));
        assert!(content.contains("pub fn r#async(&mut self, value: i32)"));
        // The builder's own methods are still generated exactly once.
        assert_eq!(content.matches("pub fn new(writer").count(), 3);
        assert_eq!(content.matches("pub fn finish<W").count(), 3);
        // Oneofs, and oneof members (whose builder defines `new`), are escaped too.
        assert!(content.contains("pub fn new_<F>(&mut self, f: F)"));
        assert!(content.contains("pub fn new_(self, value: i32)"));
    }

    #[test]
    fn test_compile_rejects_fields_colliding_with_escaped_builder_methods() {
        for proto in [
            "syntax = \"proto2\";\nmessage M { optional int32 new = 1; optional int32 new_ = 2; }\n",
            "syntax = \"proto2\";\nmessage M { oneof o { int32 new = 1; int32 new_ = 2; } }\n",
        ] {
            let err = compile_protos(&[("names.proto", proto)]).unwrap_err();
            assert!(
                matches!(err, Error::GeneratedNameCollision { ref name, .. } if name == "new_"),
                "unexpected error for {proto:?}: {err}"
            );
        }
    }

    #[test]
    fn test_compile_rejects_colliding_generated_types() {
        for proto in [
            // A message whose builder name matches another message.
            "syntax = \"proto3\";\nmessage Foo {}\nmessage FooBuilder {}\n",
            // Oneof builder names that collide across messages.
            "syntax = \"proto3\";\n\
             message Foo { oneof bar_kind { int32 a = 1; } }\n\
             message FooBar { oneof kind { int32 b = 1; } }\n",
            // The submodule for `Foo`'s nested types collides with the lowercase message `foo`.
            "syntax = \"proto3\";\nmessage Foo { message Inner {} }\nmessage foo {}\n",
            // Nested scopes are checked too.
            "syntax = \"proto3\";\nmessage Outer { message A {} message ABuilder {} }\n",
        ] {
            let err = compile_protos(&[("types.proto", proto)]).unwrap_err();
            assert!(
                matches!(err, Error::GeneratedNameCollision { .. }),
                "unexpected error for {proto:?}: {err}"
            );
        }
    }

    #[test]
    fn test_compile_message_submodule_colliding_with_child_package() {
        let child = "syntax = \"proto3\";\npackage a.foo;\nmessage Bar { int32 y = 1; }\n";

        // A message with only a oneof has no submodule, so it can share its name with a child package.
        let temp = compile_protos(&[
            (
                "a.proto",
                "syntax = \"proto3\";\npackage a;\nmessage Foo { oneof kind { int32 x = 1; } }\n",
            ),
            ("afoo.proto", child),
        ])
        .unwrap();
        let parent = fs::read_to_string(temp.path().join("output/a/mod.rs")).unwrap();
        assert_eq!(parent.matches("pub mod foo").count(), 1, "{parent}");
        assert!(parent.contains("pub struct FooKindOneOfBuilder"));

        // A message with nested types needs a `foo` submodule, which can't coexist with the child package's module.
        let err = compile_protos(&[
            (
                "a.proto",
                "syntax = \"proto3\";\npackage a;\nmessage Foo { message Inner {} Inner i = 1; }\n",
            ),
            ("afoo.proto", child),
        ])
        .unwrap_err();
        assert!(
            matches!(err, Error::GeneratedNameCollision { ref conflict, .. } if conflict.contains("child package")),
            "unexpected error: {err}"
        );

        // The same applies to intermediate packages that have no definitions of their own.
        let err = compile_protos(&[
            (
                "a.proto",
                "syntax = \"proto3\";\npackage a;\nmessage Foo { enum E { E0 = 0; } }\n",
            ),
            (
                "afoobar.proto",
                "syntax = \"proto3\";\npackage a.foo.bar;\nmessage Bar { int32 y = 1; }\n",
            ),
        ])
        .unwrap_err();
        assert!(
            matches!(err, Error::GeneratedNameCollision { .. }),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_compile_parent_and_child_packages() {
        let temp = tempdir().unwrap();

        let proto1 = temp.path().join("parent.proto");
        fs::write(
            &proto1,
            "syntax = \"proto3\";\npackage a.b;\nmessage Parent { string name = 1; }\n",
        )
        .unwrap();

        let proto2 = temp.path().join("child.proto");
        fs::write(
            &proto2,
            "syntax = \"proto3\";\npackage a.b.c;\nmessage Child { int32 value = 1; }\n",
        )
        .unwrap();

        let output_dir = temp.path().join("output");
        ConfigBuilder::new()
            .input_files(&[&proto1, &proto2])
            .output_dir(&output_dir)
            .include_paths(&[temp.path()])
            .compile()
            .unwrap();

        // Parent package should be at a/b/mod.rs (not a/b.rs) since it has a child package
        assert!(
            !output_dir.join("a/b.rs").exists(),
            "a/b.rs should not exist when a/b/ directory is needed"
        );
        let parent_content = fs::read_to_string(output_dir.join("a/b/mod.rs")).unwrap();
        assert!(
            parent_content.contains("pub struct ParentBuilder"),
            "Parent types missing from a/b/mod.rs"
        );
        // mod.rs should also declare the child module
        assert!(
            parent_content.contains("pub mod c;"),
            "Child module declaration missing from a/b/mod.rs"
        );

        // Child package should be at a/b/c.rs
        let child_content = fs::read_to_string(output_dir.join("a/b/c.rs")).unwrap();
        assert!(
            child_content.contains("pub struct ChildBuilder"),
            "Child types missing from a/b/c.rs"
        );
    }

    #[test]
    fn test_compile_snake_cases_and_escapes_package_modules() {
        let temp = compile_protos(&[
            (
                "upper.proto",
                "syntax = \"proto3\";\npackage Foo.BarBaz;\nmessage M { int32 a = 1; }\n",
            ),
            (
                "keywords.proto",
                "syntax = \"proto3\";\npackage async.type.self;\nmessage M { int32 a = 1; }\n",
            ),
        ])
        .unwrap();
        let output = temp.path().join("output");
        assert!(output.join("foo/bar_baz.rs").exists());
        assert!(output.join("async_/type_/self_.rs").exists());

        let root = fs::read_to_string(output.join("mod.rs")).unwrap();
        assert!(root.contains("pub mod foo;"), "{root}");
        assert!(root.contains("pub mod async_;"), "{root}");
        assert!(
            fs::read_to_string(output.join("foo/mod.rs"))
                .unwrap()
                .contains("pub mod bar_baz;")
        );
        assert!(
            fs::read_to_string(output.join("async_/type_/mod.rs"))
                .unwrap()
                .contains("pub mod self_;")
        );
    }

    #[test]
    fn test_compile_merges_packages_with_the_same_module() {
        // `Foo.Bar` and `foo.bar` are both generated as the module `foo::bar`, so they are written to the same file.
        // Types are still resolved by their full `.proto` names.
        let temp = compile_protos(&[
            (
                "upper.proto",
                "syntax = \"proto3\";\npackage Foo.Bar;\nmessage Upper { Lower lower = 1; }\n\
                 message Lower { int32 a = 1; }\n",
            ),
            (
                "lower.proto",
                "syntax = \"proto3\";\npackage foo.bar;\nmessage Other { int32 b = 1; }\n",
            ),
        ])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/foo/bar.rs")).unwrap();
        assert!(content.contains("pub struct UpperBuilder"));
        assert!(content.contains("pub struct OtherBuilder"));

        // Names that collide once merged are an error.
        let err = compile_protos(&[
            (
                "upper.proto",
                "syntax = \"proto3\";\npackage Foo;\nmessage M { int32 a = 1; }\n",
            ),
            (
                "lower.proto",
                "syntax = \"proto3\";\npackage foo;\nmessage M { int32 b = 1; }\n",
            ),
        ])
        .unwrap_err();
        assert!(
            matches!(err, Error::GeneratedNameCollision { ref name, .. } if name == "M"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn test_compile_snake_cases_and_escapes_file_modules() {
        let temp = compile_protos(&[
            (
                "MyProtos.proto",
                "syntax = \"proto3\";\nmessage M { int32 a = 1; }\n",
            ),
            (
                "type.proto",
                "syntax = \"proto3\";\nmessage N { int32 a = 1; }\n",
            ),
            (
                "2-things.proto",
                "syntax = \"proto3\";\nmessage O { int32 a = 1; }\n",
            ),
        ])
        .unwrap();
        let output = temp.path().join("output");
        assert!(output.join("my_protos.rs").exists());
        assert!(output.join("type_.rs").exists());
        assert!(output.join("_2_things.rs").exists());
        let root = fs::read_to_string(output.join("mod.rs")).unwrap();
        assert!(root.contains("pub mod my_protos;"));
        assert!(root.contains("pub mod type_;"));
        assert!(root.contains("pub mod _2_things;"));
    }

    #[test]
    fn test_compile_rejects_file_modules_that_collide() {
        let proto = "syntax = \"proto3\";\nmessage M { int32 a = 1; }\n";

        // Two files without a package, with the same module name.
        let temp = tempdir().unwrap();
        for dir in ["a", "b"] {
            fs::create_dir(temp.path().join(dir)).unwrap();
            fs::write(temp.path().join(dir).join("common.proto"), proto).unwrap();
        }
        let err = ConfigBuilder::new()
            .input_files(&[
                temp.path().join("a/common.proto"),
                temp.path().join("b/common.proto"),
            ])
            .output_dir(temp.path().join("output"))
            .include_paths(&[temp.path()])
            .compile()
            .unwrap_err();
        assert!(
            matches!(err, Error::GeneratedNameCollision { ref name, .. } if name == "common"),
            "unexpected error: {err}"
        );

        // A file without a package whose module matches a package's module, or the parent of one.
        for package in ["common", "Common.inner"] {
            let err = compile_protos(&[
                ("common.proto", proto),
                (
                    "pkg.proto",
                    &format!(
                        "syntax = \"proto3\";\npackage {package};\nmessage N {{ int32 a = 1; }}\n"
                    ),
                ),
            ])
            .unwrap_err();
            assert!(
                matches!(err, Error::GeneratedNameCollision { ref name, .. } if name == "common"),
                "unexpected error for {package}: {err}"
            );
        }
    }

    #[test]
    fn test_compile_renames_fields_named_like_reserved_builder_methods() {
        let temp = compile_protos(&[(
            "methods.proto",
            "syntax = \"proto3\";\n\
             message I {}\n\
             message M { int32 reset = 1; int32 from_writer = 2; int32 into_writer = 3; repeated I new = 4;\n\
             repeated int32 finish = 5; map<string, int32> finish_length_delimited = 6; }\n",
        )])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/methods.rs")).unwrap();
        assert!(content.contains("pub fn reset_(&mut self, value: i32)"));
        assert!(content.contains("pub fn from_writer_(&mut self, value: i32)"));
        assert!(content.contains("pub fn into_writer_(&mut self, value: i32)"));
        // The method for a repeated message field is `add_<name>`, which never needs renaming.
        assert!(
            content.contains("pub fn add_new<F>(&mut self, f: F)"),
            "{content}"
        );
        assert!(content.contains("pub fn finish_<F>(&mut self, f: F)"));
        assert!(content.contains("pub fn finish_length_delimited_<F>(&mut self, f: F)"));
    }

    #[test]
    fn test_compile_keyword_names_use_raw_identifiers() {
        let temp = compile_protos(&[(
            "kw.proto",
            "syntax = \"proto3\";\n\
             message type { message gen { int32 a = 1; } gen async = 1; repeated gen try = 2; oneof match { int32 dyn = 3; } }\n\
             message self { int32 self = 1; int32 Self = 2; }\n\
             enum while { fn = 0; Self = 1; }\n",
        )]);
        // `self` and `Self` are both snake_cased to `self` (and escaped to `self_`).
        assert!(
            matches!(temp, Err(Error::GeneratedNameCollision { ref name, .. }) if name == "self_"),
            "unexpected result: {temp:?}"
        );

        let temp = compile_protos(&[(
            "kw.proto",
            "syntax = \"proto3\";\n\
             message type { message gen { int32 a = 1; } gen async = 1; repeated gen try = 2; oneof match { int32 dyn = 3; } }\n\
             message self { int32 self = 1; int32 super = 2; }\n\
             enum while { fn = 0; Self = 1; }\n",
        )])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/kw.rs")).unwrap();
        for expected in [
            "pub struct r#type;",
            "pub struct typeBuilder<'w",
            "pub mod type_ {",
            "pub struct r#gen;",
            "pub struct genBuilder<'w",
            "pub fn r#async<F>(&mut self, f: F)",
            "&mut self::type_::genBuilder<'a, S>",
            "pub fn add_try<F>(&mut self, f: F)",
            "pub fn r#match<F>(&mut self, f: F)",
            "pub struct typeMatchOneOfBuilder<'w",
            "pub fn r#dyn(self, value: i32)",
            "pub struct self_;",
            "pub struct self_Builder<'w",
            "pub fn self_(&mut self, value: i32)",
            "pub fn super_(&mut self, value: i32)",
            "pub enum r#while {",
            "    r#fn = 0,",
            "    Self_ = 1,",
            "Self::Self_ => \"Self\",",
        ] {
            assert!(
                content.contains(expected),
                "missing {expected:?} in:\n{content}"
            );
        }
    }

    #[test]
    fn test_compile_rejects_colliding_enum_values() {
        for proto in [
            // `Self` is escaped to `Self_`.
            "syntax = \"proto3\";\nenum E { Self = 0; Self_ = 1; }\n",
            // Alias constants share a namespace with the enum's associated functions.
            "syntax = \"proto3\";\nenum E { option allow_alias = true; A = 0; as_str_name = 0; }\n",
        ] {
            let err = compile_protos(&[("enums.proto", proto)]).unwrap_err();
            assert!(
                matches!(err, Error::GeneratedNameCollision { .. }),
                "unexpected error for {proto:?}: {err}"
            );
        }
    }

    /// Returns the contents of every file under `dir` (apart from the manifests of generated files), keyed by their
    /// paths relative to `dir`.
    fn read_tree(dir: &Path) -> BTreeMap<PathBuf, String> {
        fn visit(root: &Path, dir: &Path, files: &mut BTreeMap<PathBuf, String>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.ends_with(MANIFEST_FILE) {
                    continue;
                } else if path.is_dir() {
                    visit(root, &path, files);
                } else {
                    let relative = path.strip_prefix(root).unwrap().to_path_buf();
                    files.insert(relative, fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut files = BTreeMap::new();
        visit(dir, dir, &mut files);
        files
    }

    /// Writes the given `(file name, contents)` pairs to `dir`, returning their paths.
    fn write_protos(dir: &Path, files: &[(&str, &str)]) -> Vec<PathBuf> {
        files
            .iter()
            .map(|(name, contents)| {
                let path = dir.join(name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                fs::write(&path, contents).unwrap();
                path
            })
            .collect()
    }

    const NESTED_PACKAGES: &[(&str, &str)] = &[
        (
            "a.proto",
            "syntax = \"proto3\";\npackage x.a;\nmessage A { int32 v = 1; }\nenum E { Z = 0; }\n",
        ),
        (
            "b.proto",
            "syntax = \"proto3\";\npackage x.a.b;\nmessage B { map<string, int32> m = 1; }\n",
        ),
        (
            "c.proto",
            "syntax = \"proto3\";\npackage x.c.d;\nmessage C { repeated int32 r = 1; }\n",
        ),
        ("file.proto", "syntax = \"proto3\";\nmessage F {}\n"),
        (
            "more_a.proto",
            "syntax = \"proto2\";\npackage x.a;\nmessage A2 { required int32 v = 1; }\n",
        ),
    ];

    #[test]
    fn test_compile_output_is_deterministic() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(temp.path(), NESTED_PACKAGES);
        let compile = |output: &Path| {
            ConfigBuilder::new()
                .input_files(&inputs)
                .output_dir(output)
                .include_paths(&[temp.path()])
                .compile_with(None, &mut io::sink())
                .unwrap();
            read_tree(output)
        };

        let first = compile(&temp.path().join("first"));
        // Compiling again, into the same directory or a fresh one, produces exactly the same files.
        assert_eq!(compile(&temp.path().join("first")), first);
        assert_eq!(compile(&temp.path().join("second")), first);

        // `/`-separated on every platform, so the expected list below holds on Windows too.
        let paths: Vec<_> = first.keys().map(|p| manifest_entry(p)).collect();
        assert_eq!(
            paths,
            [
                "file.rs",
                "mod.rs",
                "x/a/b.rs",
                "x/a/mod.rs",
                "x/c/d.rs",
                "x/c/mod.rs",
                "x/mod.rs",
            ]
        );
        // Every generated file is marked as such, and module declarations are sorted.
        for (path, contents) in &first {
            assert!(
                contents.starts_with(&format!("{MAGIC_HEADER}\n")),
                "{}",
                path.display()
            );
        }
        let root = &first[Path::new("mod.rs")];
        let file = root.find("pub mod file;").unwrap();
        let x = root.find("pub mod x;").unwrap();
        assert!(file < x, "{root}");
        assert!(
            root.contains("/// Code generated by piecemeal-build for the file `file.proto`.\n")
        );
        assert!(root.contains("/// Code generated by piecemeal-build for the packages in `x`.\n"));
        let a = &first[Path::new("x/a/mod.rs")];
        assert!(a.contains("// Generated by piecemeal-build from 'a.proto', 'more_a.proto'."));
        assert!(a.contains("/// Code generated by piecemeal-build for the package `x.a.b`.\n"));
        assert!(a.ends_with("pub mod b;\n"), "{a}");
    }

    #[test]
    fn test_compile_prunes_stale_generated_files() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(temp.path(), NESTED_PACKAGES);
        let output = temp.path().join("output");
        let compile = |inputs: &[PathBuf]| {
            ConfigBuilder::new()
                .input_files(inputs)
                .output_dir(&output)
                .include_paths(&[temp.path()])
                .compile_with(None, &mut io::sink())
                .unwrap();
        };
        compile(&inputs);

        // Files that weren't generated (even `.rs` files, and files that mention the header after the first line) are
        // never deleted.
        let user_files = [
            ("notes.txt", "notes".to_string()),
            ("user.rs", "// Hand-written.\n".to_string()),
            ("x/c/user.rs", format!("// Hand-written.\n{MAGIC_HEADER}\n")),
        ];
        for (path, contents) in &user_files {
            fs::write(output.join(path), contents).unwrap();
        }
        // Nor are generated files that this compilation didn't generate, such as those generated by another
        // compilation into a subdirectory.
        let other_files = [
            ("nested/mod.rs", format!("{MAGIC_HEADER}\npub mod other;\n")),
            ("nested/other.rs", format!("{MAGIC_HEADER}\n")),
        ];
        fs::create_dir_all(output.join("nested")).unwrap();
        for (path, contents) in &other_files {
            fs::write(output.join(path), contents).unwrap();
        }
        // Generated files from earlier compilations are, though, even in directories that are no longer generated.
        let old = write_protos(
            temp.path(),
            &[(
                "old.proto",
                "syntax = \"proto3\";\npackage old.pkg;\nmessage Old {}\n",
            )],
        );
        compile(&[inputs.clone(), old].concat());
        assert!(output.join("old/pkg.rs").is_file());
        // Unless they've been replaced by hand-written files.
        fs::write(output.join("x/c/d.rs"), "// Replaced.\n").unwrap();

        // Remove `x.c.d`, `file.proto` and `old.pkg`, and recompile.
        let remaining: Vec<PathBuf> = inputs
            .iter()
            .filter(|p| !p.ends_with("c.proto") && !p.ends_with("file.proto"))
            .cloned()
            .collect();
        compile(&remaining);

        let tree = read_tree(&output);
        let paths: Vec<_> = tree.keys().map(|p| manifest_entry(p)).collect();
        assert_eq!(
            paths,
            [
                "mod.rs",
                "nested/mod.rs",
                "nested/other.rs",
                "notes.txt",
                "user.rs",
                "x/a/b.rs",
                "x/a/mod.rs",
                "x/c/d.rs",
                "x/c/user.rs",
                "x/mod.rs",
            ]
        );
        assert_eq!(
            fs::read_to_string(output.join(MANIFEST_FILE)).unwrap(),
            format!("{MANIFEST_HEADER}\nmod.rs\nx/a/b.rs\nx/a/mod.rs\nx/mod.rs\n")
        );
        // Directories left empty are removed, and `mod.rs` files only declare the modules that still exist.
        assert!(!output.join("old").exists());
        assert!(!tree[Path::new("mod.rs")].contains("pub mod file;"));
        assert!(!tree[Path::new("x/mod.rs")].contains("pub mod c;"));
        for (path, contents) in user_files.iter().chain(&other_files) {
            assert_eq!(&tree[Path::new(path)], contents);
        }
        assert_eq!(tree[Path::new("x/c/d.rs")], "// Replaced.\n");

        // The output is the same as if it had been generated from scratch, apart from the user's files.
        let fresh = temp.path().join("fresh");
        ConfigBuilder::new()
            .input_files(&remaining)
            .output_dir(&fresh)
            .include_paths(&[temp.path()])
            .compile_with(None, &mut io::sink())
            .unwrap();
        let mut generated = tree;
        for (path, _) in user_files.iter().chain(&other_files) {
            generated.remove(Path::new(path));
        }
        generated.remove(Path::new("x/c/d.rs"));
        assert_eq!(generated, read_tree(&fresh));
    }

    #[test]
    fn test_compile_leaves_hand_written_mod_files_alone() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(
            temp.path(),
            &[(
                "a.proto",
                "syntax = \"proto3\";\npackage x.a;\nmessage A {}\n",
            )],
        );
        let output = temp.path().join("output");
        fs::create_dir_all(output.join("x")).unwrap();
        fs::write(output.join("mod.rs"), "// Mine.\npub mod x;\n").unwrap();
        fs::write(output.join("x/mod.rs"), "// Also mine.\npub mod a;\n").unwrap();

        ConfigBuilder::new()
            .input_files(&inputs)
            .output_dir(&output)
            .include_paths(&[temp.path()])
            .compile_with(None, &mut io::sink())
            .unwrap();

        assert_eq!(
            fs::read_to_string(output.join("mod.rs")).unwrap(),
            "// Mine.\npub mod x;\n"
        );
        assert_eq!(
            fs::read_to_string(output.join("x/mod.rs")).unwrap(),
            "// Also mine.\npub mod a;\n"
        );
        assert!(
            fs::read_to_string(output.join("x/a.rs"))
                .unwrap()
                .starts_with(MAGIC_HEADER)
        );
    }

    #[test]
    fn test_compile_always_writes_root_mod_file() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(temp.path(), &[("empty.proto", "syntax = \"proto3\";\n")]);
        let output = temp.path().join("output");
        ConfigBuilder::new()
            .input_files(&inputs)
            .output_dir(&output)
            .include_paths(&[temp.path()])
            .compile_with(None, &mut io::sink())
            .unwrap();
        assert_eq!(
            read_tree(&output).into_iter().collect::<Vec<_>>(),
            [(
                PathBuf::from("mod.rs"),
                format!(
                    "{MAGIC_HEADER}\n// Generated by piecemeal-build. Do not modify directly.\n"
                )
            )]
        );
    }

    #[test]
    fn test_compile_emits_rerun_if_changed_for_files_read() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(
            temp.path(),
            &[
                (
                    "main.proto",
                    "syntax = \"proto3\";\nimport \"dep.proto\";\nmessage Main { int32 d = 1; }\n",
                ),
                (
                    "dep.proto",
                    "syntax = \"proto3\";\nimport \"deps/leaf.proto\";\nmessage Dep { Leaf l = 1; }\n",
                ),
                ("deps/leaf.proto", "syntax = \"proto3\";\nmessage Leaf {}\n"),
                ("unused.proto", "syntax = \"proto3\";\nmessage Unused {}\n"),
            ],
        );
        let main = &inputs[0];
        let out_dir = temp.path().join("out_dir");
        let compile = |out_dir: Option<&Path>, emit: Option<bool>| {
            let mut config = ConfigBuilder::new()
                .input_files(&[main])
                .output_dir(temp.path().join("output"))
                .include_paths(&[temp.path()]);
            if let Some(emit) = emit {
                config = config.emit_rerun_if_changed(emit);
            }
            let mut cargo = Vec::new();
            config.compile_with(out_dir, &mut cargo).unwrap();
            String::from_utf8(cargo).unwrap()
        };

        // In a build script, every file that's read (the input, and its direct and indirect imports) is reported, but
        // no other files are.
        let expected: BTreeSet<String> = [
            main.clone(),
            temp.path().join("dep.proto"),
            temp.path().join("deps/leaf.proto"),
        ]
        .iter()
        .map(|p| format!("cargo:rerun-if-changed={}", p.display()))
        .collect();
        let printed = compile(Some(&out_dir), None);
        assert_eq!(
            printed.lines().map(String::from).collect::<BTreeSet<_>>(),
            expected
        );
        assert_eq!(printed.lines().count(), 3, "{printed}");
        // Nothing else is printed.
        assert!(printed.lines().all(|l| l.starts_with("cargo:")));

        // Outside of a build script, nothing is printed, unless asked for.
        assert_eq!(compile(None, None), "");
        assert_eq!(compile(Some(&out_dir), Some(false)), "");
        assert_eq!(compile(None, Some(true)), printed);
    }

    #[test]
    fn test_compile_defaults_output_dir_to_out_dir() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(
            temp.path(),
            &[(
                "a.proto",
                "syntax = \"proto3\";\npackage a;\nmessage A {}\n",
            )],
        );
        let out_dir = temp.path().join("out_dir");
        ConfigBuilder::new()
            .input_files(&inputs)
            .include_paths(&[temp.path()])
            .compile_with(Some(&out_dir), &mut io::sink())
            .unwrap();
        assert!(out_dir.join("mod.rs").is_file());
        assert!(out_dir.join("a.rs").is_file());

        // An explicit output directory takes precedence.
        let output = temp.path().join("output");
        ConfigBuilder::new()
            .input_files(&inputs)
            .include_paths(&[temp.path()])
            .output_dir(&output)
            .compile_with(Some(&temp.path().join("unused")), &mut io::sink())
            .unwrap();
        assert!(output.join("a.rs").is_file());
        assert!(!temp.path().join("unused").exists());

        // Without either, there's nowhere to write to.
        let err = ConfigBuilder::new()
            .input_files(&inputs)
            .include_paths(&[temp.path()])
            .compile_with(None, &mut io::sink())
            .unwrap_err();
        assert!(matches!(err, Error::NoOutputDirectory));
        assert!(err.to_string().contains("OUT_DIR"), "{err}");
    }

    #[test]
    fn test_compile_carries_comments_into_docs() {
        let temp = compile_protos(&[(
            "docs.proto",
            "syntax = \"proto2\";\npackage docs;\n\
             // Leading comment with a ```rust\n// code block```.\n\
             message M {\n  // About f.\n  required int32 f = 1;\n  optional int32 g = 2; // Trailing.\n\n  \
             // Detached.\n\n  repeated M children = 3;\n}\n",
        )])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/docs.rs")).unwrap();
        for expected in [
            "/// The Protocol Buffers message `docs.M`.\n///\n/// ````text\n/// Leading comment with a ```rust\n\
             /// code block```.\n/// ````\n",
            "    /// Writes the field `f` (number 1, `required int32`).\n    ///\n    /// ```text\n    /// About f.\n    \
             /// ```\n    ///\n    /// The field is `required`, but this isn't checked",
            "    /// Writes the field `g` (number 2, `optional int32`).\n    ///\n    /// Each call",
            "    /// Adds an element to the field `children` (number 3, `repeated docs.M`), populated by the closure \
             `f`.\n    ///\n    /// If `f`",
        ] {
            assert!(
                content.contains(expected),
                "missing {expected:?} in:\n{content}"
            );
        }
        assert!(!content.contains("Trailing"));
        assert!(!content.contains("Detached"));
    }

    #[test]
    fn test_compile_keeps_output_of_compilations_into_subdirectories() {
        let temp = tempdir().unwrap();
        let a = write_protos(
            temp.path(),
            &[(
                "ab.proto",
                "syntax = \"proto3\";\npackage alpha.beta;\nmessage AB {}\n",
            )],
        );
        let x = write_protos(
            temp.path(),
            &[(
                "x.proto",
                "syntax = \"proto3\";\npackage gamma;\nmessage X {}\n",
            )],
        );
        let out_dir = temp.path().join("out_dir");
        let compile = |inputs: &[PathBuf], output: Option<&Path>| {
            let mut config = ConfigBuilder::new()
                .input_files(inputs)
                .include_paths(&[temp.path()]);
            if let Some(output) = output {
                config = config.output_dir(output);
            }
            config
                .compile_with(Some(&out_dir), &mut io::sink())
                .unwrap();
        };
        // As in a build script that writes one set of protos to a subdirectory of `OUT_DIR`, and another to `OUT_DIR`.
        for _ in 0..2 {
            compile(&a, Some(&out_dir.join("protos/a")));
            compile(&x, None);
        }
        let paths: Vec<_> = read_tree(&out_dir)
            .into_keys()
            .map(|p| manifest_entry(&p))
            .collect();
        assert_eq!(
            paths,
            [
                "gamma.rs",
                "mod.rs",
                "protos/a/alpha/beta.rs",
                "protos/a/alpha/mod.rs",
                "protos/a/mod.rs"
            ]
        );
    }

    #[test]
    fn test_compile_only_prunes_valid_manifest_entries() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(
            temp.path(),
            &[(
                "a.proto",
                "syntax = \"proto3\";\npackage a;\nmessage A {}\n",
            )],
        );
        let output = temp.path().join("output");
        let compile = || {
            ConfigBuilder::new()
                .input_files(&inputs)
                .output_dir(&output)
                .include_paths(&[temp.path()])
                .compile_with(None, &mut io::sink())
                .unwrap();
        };
        compile();

        // A modified manifest can't be used to delete files outside the output directory, or that aren't `.rs` files.
        let outside = temp.path().join("outside.rs");
        fs::write(&outside, format!("{MAGIC_HEADER}\n")).unwrap();
        let not_rs = output.join("notes.txt");
        fs::write(&not_rs, format!("{MAGIC_HEADER}\n")).unwrap();
        let manifest = output.join(MANIFEST_FILE);
        let mut contents = fs::read_to_string(&manifest).unwrap();
        contents.push_str("../outside.rs\n/outside.rs\n./a.rs\nnotes.txt\n");
        fs::write(&manifest, contents).unwrap();
        compile();
        assert!(outside.is_file());
        assert!(not_rs.is_file());
        assert!(output.join("a.rs").is_file());

        // A manifest that isn't one (without the header) is ignored.
        let stale = output.join("stale.rs");
        fs::write(&stale, format!("{MAGIC_HEADER}\n")).unwrap();
        fs::write(&manifest, "stale.rs\n").unwrap();
        compile();
        assert!(stale.is_file());
        assert_eq!(
            fs::read_to_string(&manifest).unwrap(),
            format!("{MANIFEST_HEADER}\na.rs\nmod.rs\n")
        );
    }

    #[test]
    fn test_compile_ignores_input_files_listed_twice() {
        let temp = tempdir().unwrap();
        let inputs = write_protos(
            temp.path(),
            &[(
                "c7.proto",
                "syntax = \"proto3\";\nenum E { Z = 0; }\nmessage M {}\n",
            )],
        );
        let output = temp.path().join("output");
        ConfigBuilder::new()
            .input_files(&[
                inputs[0].clone(),
                temp.path().join("./c7.proto"),
                inputs[0].clone(),
            ])
            .output_dir(&output)
            .include_paths(&[temp.path()])
            .compile_with(None, &mut io::sink())
            .unwrap();
        let code = fs::read_to_string(output.join("c7.rs")).unwrap();
        assert_eq!(code.matches("pub enum E {").count(), 1);
        assert!(code.contains("from 'c7.proto'. Do not modify"), "{code}");
    }

    #[cfg(unix)]
    #[test]
    fn test_compile_sanitizes_file_names_in_docs() {
        let name = "evil\ncompile_error!(\"x\");\n.proto";
        let temp = compile_protos(&[(name, "syntax = \"proto3\";\nmessage M {}\n")]).unwrap();
        let root = fs::read_to_string(temp.path().join("output/mod.rs")).unwrap();
        assert!(
            root.contains("/// Code generated by piecemeal-build for the file `evil compile_error!(\"x\"); .proto`.\n"),
            "{root}"
        );
        for line in root.lines() {
            assert!(
                !line.starts_with("compile_error!"),
                "unexpected code in:\n{root}"
            );
        }
    }

    #[test]
    fn test_compile_collision_errors_name_the_definitions() {
        // Packages that differ only in case, both defining `M`.
        let err = compile_protos(&[
            (
                "upper.proto",
                "syntax = \"proto3\";\npackage Foo.bar;\nmessage M {}\n",
            ),
            (
                "lower.proto",
                "syntax = \"proto3\";\npackage foo.bar;\nmessage M {}\n",
            ),
        ])
        .unwrap_err()
        .to_string();
        assert!(err.starts_with("generated Rust name collision in module `foo::bar`: `M` would be generated for both message `"), "{err}");
        assert!(
            err.contains("`Foo.bar.M` (in '") && err.contains("upper.proto')"),
            "{err}"
        );
        assert!(
            err.contains("`foo.bar.M` (in '") && err.contains("lower.proto')"),
            "{err}"
        );

        // Names that are escaped are reported as written in the `.proto` file.
        let err = compile_protos(&[(
            "prims.proto",
            "syntax = \"proto3\";\npackage p;\nmessage i32 {}\nmessage i32_ {}\n",
        )])
        .unwrap_err()
        .to_string();
        assert!(err.contains("both message `p.i32` (in '"), "{err}");
        assert!(err.contains("and message `p.i32_` (in '"), "{err}");

        // Collisions between modules in the root module don't mention a module.
        let err = compile_protos(&[
            ("common.proto", "syntax = \"proto3\";\nmessage M {}\n"),
            (
                "pkg.proto",
                "syntax = \"proto3\";\npackage Common;\nmessage N {}\n",
            ),
        ])
        .unwrap_err()
        .to_string();
        assert!(
            err.starts_with(
                "generated Rust name collision: `common` would be generated for both the file '"
            ),
            "{err}"
        );
        assert!(err.contains("and the package 'Common' (in '"), "{err}");
    }

    #[test]
    fn test_compile_undefined_type_error_is_located() {
        let err = compile_protos(&[(
            "bad.proto",
            "syntax = \"proto3\";\r\npackage s;\r\nmessage A {\r\n  message B {\r\n    int32 a = 1;\r\n    \
             repeated strin b = 2;\r\n  }\r\n}\r\n",
        )])
        .unwrap_err();
        let Error::MessageOrEnumNotFound {
            ref file,
            line,
            column,
            ref name,
            ref message,
            ..
        } = err
        else {
            panic!("unexpected error: {err}");
        };
        assert!(file.ends_with("bad.proto"), "{}", file.display());
        assert_eq!((line, column), (6, 14));
        assert_eq!(name, "strin");
        assert_eq!(message, "s.A.B");
        assert!(
            err.to_string().ends_with(
                "bad.proto:6:14: could not find message or enum 'strin', the type of field 'b' in message s.A.B"
            ),
            "{err}"
        );
    }

    #[test]
    fn test_compile_lowercase_messages_with_nested_types() {
        let temp = compile_protos(&[(
            "lower.proto",
            "syntax = \"proto3\";\npackage lower;\n\
             message union { message raw { int32 a = 1; } raw r = 1; }\n\
             message foo_bar { enum Kind { K = 0; } Kind k = 1; }\n\
             message i32 { message Inner {} Inner i = 1; }\n",
        )])
        .unwrap();
        let content = fs::read_to_string(temp.path().join("output/lower.rs")).unwrap();
        for expected in [
            "pub struct union;",
            "pub mod union_ {",
            "pub struct raw;",
            "&mut self::union_::rawBuilder<'a, S>",
            "pub struct foo_bar;",
            "pub mod foo_bar_ {",
            "pub struct i32_;",
            "pub mod i32__ {",
        ] {
            assert!(
                content.contains(expected),
                "missing {expected:?} in:\n{content}"
            );
        }
    }
}
