//! `lc-plugin-host`: runs one LovelyCarve plugin library out of process and
//! serves it to LovelyCarve as LPP frames on stdin/stdout.
//!
//! The loader holds no plugin logic ([`lovelycarve_plugin::bridge`] does
//! the work). Host requests become plugin calls on worker threads, and the
//! plugin's host calls become LPP requests back to LovelyCarve over the same
//! pipes. LovelyCarve keeps the process in its resource boundary (a Windows
//! Job Object with a memory limit) and kills it to cancel work. Diagnostics
//! go to stderr, which LovelyCarve records as plugin log output; stdout
//! carries protocol frames only.
//!
//! `lc-plugin-host --describe --library <path>` prints the library's
//! package descriptor as JSON instead, with `library` set to the library's
//! name; the plugin build writes it next to the library as `plugin.json`.
//! `lc-plugin-host --declare <package directory>` prints the descriptor of
//! a declarative package built from its `package.toml` (no library), which
//! the build writes as the package's `plugin.json`.

use std::{
    ffi::OsString,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use lovelycarve_plugin::bridge;

#[derive(Debug, PartialEq)]
enum Mode {
    Serve(PathBuf),
    Describe(PathBuf),
    Declare(PathBuf),
}

fn main() -> ExitCode {
    let mode = match parse_arguments(std::env::args_os().skip(1)) {
        Ok(mode) => mode,
        Err(usage) => {
            eprintln!("{usage}");
            return ExitCode::from(2);
        }
    };
    let load = |library: &Path| {
        lovelycarve_plugin::loader::load_library(library)
            .map_err(|error| io::Error::other(error.to_string()))
    };
    let outcome = match &mode {
        Mode::Declare(directory) => declare(directory),
        Mode::Describe(library) => load(library).and_then(|entry| describe(entry, library)),
        Mode::Serve(library) => load(library).and_then(|entry| {
            let output = Box::new(BufWriter::with_capacity(64 * 1024, io::stdout()));
            bridge::serve(entry, io::stdin().lock(), output)
        }),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("lc-plugin-host: {error}");
            ExitCode::FAILURE
        }
    }
}

fn describe(entry: lovelycarve_plugin::abi::EntryFn, library: &Path) -> io::Result<()> {
    let hello = bridge::describe(entry).map_err(|error| io::Error::other(error.to_string()))?;
    let mut descriptor = hello.descriptor;
    descriptor.library = library_name(library);
    descriptor
        .validate()
        .map_err(|message| io::Error::other(format!("invalid descriptor: {message}")))?;
    let json = serde_json::to_string_pretty(&descriptor).map_err(io::Error::other)?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{json}")
}

fn declare(directory: &Path) -> io::Result<()> {
    let descriptor = lovelycarve_plugin::declarative::Source::load(directory)
        .and_then(|source| source.descriptor())
        .map_err(io::Error::other)?;
    let json = serde_json::to_string_pretty(&descriptor).map_err(io::Error::other)?;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{json}")
}

/// The platform-neutral name of a library file: `linuxinfo` for
/// `linuxinfo.dll`, `liblinuxinfo.so` and `liblinuxinfo.dylib`.
fn library_name(library: &Path) -> String {
    let stem = library
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    if cfg!(windows) {
        stem
    } else {
        stem.strip_prefix("lib").map(str::to_owned).unwrap_or(stem)
    }
}

fn parse_arguments(arguments: impl Iterator<Item = OsString>) -> Result<Mode, &'static str> {
    const USAGE: &str = "usage: lc-plugin-host [--describe] --library <plugin library>\n       lc-plugin-host --declare <declarative package directory>";
    let arguments: Vec<OsString> = arguments.collect();
    match arguments.as_slice() {
        [flag, library] if flag == "--library" => Ok(Mode::Serve(PathBuf::from(library))),
        [flag, directory] if flag == "--declare" => Ok(Mode::Declare(PathBuf::from(directory))),
        [describe, flag, library] if describe == "--describe" && flag == "--library" => {
            Ok(Mode::Describe(PathBuf::from(library)))
        }
        _ => Err(USAGE),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_exactly_one_library_argument() {
        let arguments = |items: &[&str]| items.iter().map(OsString::from).collect::<Vec<_>>();
        assert_eq!(
            parse_arguments(arguments(&["--library", "a.dll"]).into_iter()),
            Ok(Mode::Serve(PathBuf::from("a.dll")))
        );
        assert_eq!(
            parse_arguments(arguments(&["--describe", "--library", "a.dll"]).into_iter()),
            Ok(Mode::Describe(PathBuf::from("a.dll")))
        );
        assert_eq!(
            parse_arguments(arguments(&["--declare", "plugins/demo"]).into_iter()),
            Ok(Mode::Declare(PathBuf::from("plugins/demo")))
        );
        assert!(parse_arguments(arguments(&["a.dll"]).into_iter()).is_err());
        assert!(parse_arguments(arguments(&["--library", "a", "b"]).into_iter()).is_err());
    }

    #[test]
    fn library_names_drop_the_platform_affixes() {
        assert_eq!(library_name(Path::new("dir/linuxinfo.dll")), "linuxinfo");
        let unix = library_name(Path::new("liblinuxinfo.so"));
        assert_eq!(
            unix,
            if cfg!(windows) {
                "liblinuxinfo"
            } else {
                "linuxinfo"
            }
        );
    }
}
