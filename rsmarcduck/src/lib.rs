//! A thin wrapper over the marc21 DuckDB extension.
//!
//! This crate owns no MARC logic. Everything it knows how to do is ask the
//! extension, and its whole job is to remove two chores: the `INSTALL` and
//! `LOAD` incantation, and the string-building around the extension's table
//! functions. It is a separate crate from the reference implementation it
//! sits beside, which is how that one stays dependency-free: nothing here
//! is reachable from there, and building it pulls in no `duckdb`.
//!
//! Two rules shape the design.
//!
//! **[`connect`] returns a real [`duckdb::Connection`]**, not a wrapper
//! type. Everything in the `duckdb` crate — prepared statements, Arrow
//! output, appenders, transactions, other extensions — keeps working, and
//! nothing here has to be re-exported or kept in step.
//!
//! **There are no per-function bindings.** The extension has something like
//! a hundred scalar functions; they are all reachable in SQL through the
//! connection, and generated Rust shims for them would only lag the
//! extension and go stale. What is wrapped is the handful of *table*
//! functions, because those are the ones whose call has to be built out of
//! a path and some optional arguments — and building SQL by hand is where
//! quoting bugs come from.
//!
//! ```no_run
//! # fn main() -> Result<(), rsmarcduck::Error> {
//! use rsmarcduck::{self, read_marc};
//!
//! let connection = rsmarcduck::connect()?;
//! let titles = read_marc("bibs.mrc").tags(["245"]).count(&connection)?;
//!
//! // And everything else is ordinary SQL on an ordinary connection.
//! connection.execute_batch(
//!     "CREATE TABLE t AS SELECT marc_subfield(fields, '245', 'a') AS title
//!      FROM read_marc('bibs.mrc')",
//! )?;
//! # let _ = titles;
//! # Ok(())
//! # }
//! ```

mod read;

pub use read::{
    read_alephseq, read_marc, read_marc_breaker, read_marc_subfields, read_marcjson, read_marcxml,
    Read,
};

use std::fmt;
use std::path::{Path, PathBuf};

use duckdb::{Config, Connection};

/// The environment variable naming a locally built extension binary.
pub const EXTENSION_PATH_VAR: &str = "MARC21_EXTENSION_PATH";

/// Anything that can go wrong on this side of the crate.
#[derive(Debug)]
pub enum Error {
    /// DuckDB said no.
    Duckdb(duckdb::Error),
    /// A named argument the table function in question does not take.
    NoSuchArgument {
        function: &'static str,
        argument: &'static str,
    },
    /// The extension could not be loaded, with what was tried.
    NotLoaded(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Duckdb(err) => write!(f, "{err}"),
            Error::NoSuchArgument { function, argument } => {
                write!(f, "{function} does not take a {argument} argument")
            }
            Error::NotLoaded(what) => write!(f, "could not load the marc21 extension: {what}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Duckdb(err) => Some(err),
            _ => None,
        }
    }
}

impl From<duckdb::Error> for Error {
    fn from(err: duckdb::Error) -> Error {
        Error::Duckdb(err)
    }
}

/// Result type for this module.
pub type Result<T> = std::result::Result<T, Error>;

/// Where the extension is to be found.
///
/// The default is what the maintainer of the extension actually does:
/// prefer a locally built binary named by `MARC21_EXTENSION_PATH`, and fall
/// back to the community repository when there is no local build. Loading a
/// binary from a path needs unsigned extensions allowed, which is a
/// database-level setting decided before the connection is opened, so
/// [`connect_with`] takes these options rather than a ready connection.
///
/// [`Options::from_env`] is what [`connect`] uses. The derived `Default` is
/// the empty one — no path and no fallback, which loads nothing — so that
/// building options up field by field never reaches the network by
/// accident.
#[derive(Clone, Debug, Default)]
pub struct Options {
    extension_path: Option<PathBuf>,
    community_fallback: bool,
}

impl Options {
    /// The default: `MARC21_EXTENSION_PATH` if it is set, community
    /// repository otherwise.
    pub fn from_env() -> Options {
        Options {
            extension_path: std::env::var_os(EXTENSION_PATH_VAR).map(PathBuf::from),
            community_fallback: true,
        }
    }

    /// Load only from the community repository.
    pub fn community() -> Options {
        Options {
            extension_path: None,
            community_fallback: true,
        }
    }

    /// Load only this file, and fail rather than reaching the network.
    pub fn from_path(path: impl Into<PathBuf>) -> Options {
        Options {
            extension_path: Some(path.into()),
            community_fallback: false,
        }
    }

    /// Whether to try `INSTALL marc21 FROM community` when there is no
    /// local binary, or loading one fails.
    pub fn community_fallback(mut self, allowed: bool) -> Options {
        self.community_fallback = allowed;
        self
    }

    /// The local binary this will try to load, if any.
    pub fn path(&self) -> Option<&Path> {
        self.extension_path.as_deref()
    }
}

/// An in-memory connection with marc21 loaded, under [`Options::from_env`].
pub fn connect() -> Result<Connection> {
    connect_with(None::<&Path>, &Options::from_env())
}

/// A connection to a database file, with marc21 loaded.
pub fn connect_path(database: impl AsRef<Path>) -> Result<Connection> {
    connect_with(Some(database), &Options::from_env())
}

/// A connection to `database` (or memory, for `None`) with marc21 loaded.
pub fn connect_with(database: Option<impl AsRef<Path>>, options: &Options) -> Result<Connection> {
    let mut config = Config::default();
    if options.extension_path.is_some() {
        // A locally built binary is unsigned, and this is the only moment
        // at which that can be allowed.
        config = config.allow_unsigned_extensions()?;
    }
    let connection = match database {
        Some(path) => Connection::open_with_flags(path, config)?,
        None => Connection::open_in_memory_with_flags(config)?,
    };
    load(&connection, options)?;
    Ok(connection)
}

/// Load marc21 into a connection you opened yourself.
///
/// Opening the connection with `allow_unsigned_extensions` is the caller's
/// job in that case, because DuckDB will not take the setting afterwards.
pub fn load(connection: &Connection, options: &Options) -> Result<()> {
    let mut tried = Vec::new();
    if let Some(path) = options.path() {
        let statement = format!("LOAD '{}'", quote(&path.display().to_string()));
        match connection.execute_batch(&statement) {
            Ok(()) => return Ok(()),
            Err(err) => tried.push(format!("{} ({err})", path.display())),
        }
    }
    if options.community_fallback {
        match connection.execute_batch("INSTALL marc21 FROM community; LOAD marc21;") {
            Ok(()) => return Ok(()),
            Err(err) => tried.push(format!("the community repository ({err})")),
        }
    }
    if tried.is_empty() {
        tried.push(format!(
            "nothing to try: no path given and the community fallback is off \
             (set {EXTENSION_PATH_VAR} or use Options::community)"
        ));
    }
    Err(Error::NotLoaded(tried.join("; ")))
}

/// Whether marc21 is loaded into this connection.
pub fn is_loaded(connection: &Connection) -> Result<bool> {
    let mut statement = connection.prepare(
        "SELECT count(*) FROM duckdb_extensions() \
         WHERE extension_name = 'marc21' AND loaded",
    )?;
    let count: i64 = statement.query_row((), |row| row.get(0))?;
    Ok(count > 0)
}

/// Double every single quote, so a path can go into a SQL string literal.
///
/// `LOAD` takes a literal and not a parameter, so this is the one place in
/// the module where a value is put into SQL text rather than bound.
fn quote(value: &str) -> String {
    value.replace('\'', "''")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_a_path_with_an_apostrophe_in_it() {
        assert_eq!(quote("/home/o'brien/marc21.duckdb_extension"),
                   "/home/o''brien/marc21.duckdb_extension");
    }

    #[test]
    fn options_say_what_they_will_try() {
        let options = Options::from_path("/tmp/marc21.duckdb_extension");
        assert_eq!(options.path(), Some(Path::new("/tmp/marc21.duckdb_extension")));
        assert!(!options.community_fallback);
        assert!(Options::community().path().is_none());
        assert!(Options::community().community_fallback);
    }

    #[test]
    fn loading_nothing_says_so_rather_than_succeeding() {
        let connection = Connection::open_in_memory().unwrap();
        let options = Options::default().community_fallback(false);
        let err = load(&connection, &options).unwrap_err();
        assert!(matches!(err, Error::NotLoaded(_)), "{err}");
        assert!(err.to_string().contains(EXTENSION_PATH_VAR));
    }
}
