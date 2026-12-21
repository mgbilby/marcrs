//! The extension's table functions, called with bound parameters.
//!
//! Every reader takes a path and some optional named arguments, and the
//! only interesting thing about calling one is that the values must not be
//! pasted into the SQL text. A file called `it's here.mrc` is not exotic,
//! and neither is a MARC tag arriving from a web form. So the builders here
//! produce SQL with placeholders and a matching list of values, and the
//! path never appears in the statement.
//!
//! Only the arguments a caller actually set are passed. The extension's own
//! defaults are better than any this crate could repeat, and a wrapper that
//! sent `encoding := 'utf8'` because it had to send something would be
//! overriding a decision the extension makes from Leader/09.

use duckdb::types::Value;
use duckdb::{params_from_iter, Connection, Rows};

use super::{Error, Result};

/// A table function and the named arguments it accepts, in the order they
/// are written.
struct Signature {
    name: &'static str,
    arguments: &'static [&'static str],
}

const TAGS: &[&str] = &["tags"];
const FULL: &[&str] = &["encoding", "tags", "ignore_errors"];

/// A call to one of the extension's readers, being built.
pub struct Read {
    signature: Signature,
    path: String,
    encoding: Option<String>,
    tags: Option<Vec<String>>,
    ignore_errors: Option<bool>,
}

/// Aleph sequential.
pub fn read_alephseq(path: impl Into<String>) -> Read {
    Read::new("read_alephseq", TAGS, path)
}

/// ISO 2709, one row per record with nested `fields`.
pub fn read_marc(path: impl Into<String>) -> Read {
    Read::new("read_marc", FULL, path)
}

/// Breaker mnemonic text, one row per subfield.
pub fn read_marc_breaker(path: impl Into<String>) -> Read {
    Read::new("read_marc_breaker", TAGS, path)
}

/// ISO 2709, one row per subfield — the analytical primitive.
pub fn read_marc_subfields(path: impl Into<String>) -> Read {
    Read::new("read_marc_subfields", FULL, path)
}

/// MARC-in-JSON, one row per subfield.
pub fn read_marcjson(path: impl Into<String>) -> Read {
    Read::new("read_marcjson", TAGS, path)
}

/// MARCXML, one row per subfield.
pub fn read_marcxml(path: impl Into<String>) -> Read {
    Read::new("read_marcxml", TAGS, path)
}

impl Read {
    fn new(name: &'static str, arguments: &'static [&'static str], path: impl Into<String>) -> Read {
        Read {
            signature: Signature { name, arguments },
            path: path.into(),
            encoding: None,
            tags: None,
            ignore_errors: None,
        }
    }

    /// Force the record encoding — `utf8` or `marc8` — instead of reading
    /// it from Leader/09. Only the ISO 2709 readers take one.
    pub fn encoding(mut self, encoding: impl Into<String>) -> Read {
        self.encoding = Some(encoding.into());
        self
    }

    /// Read only these tags. Every reader takes this one.
    pub fn tags<I, S>(mut self, tags: I) -> Read
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.tags = Some(tags.into_iter().map(Into::into).collect());
        self
    }

    /// Skip records the reader cannot parse rather than failing the query.
    /// Only the ISO 2709 readers take this.
    pub fn ignore_errors(mut self, ignore: bool) -> Read {
        self.ignore_errors = Some(ignore);
        self
    }

    /// The name of the table function this will call.
    pub fn function(&self) -> &'static str {
        self.signature.name
    }

    fn check(&self, argument: &'static str, set: bool) -> Result<()> {
        if set && !self.signature.arguments.contains(&argument) {
            return Err(Error::NoSuchArgument {
                function: self.signature.name,
                argument,
            });
        }
        Ok(())
    }

    /// The call itself, `read_marc(?, tags := list_value(?, ?))`, ready to
    /// go into a larger statement.
    pub fn call(&self) -> Result<String> {
        self.check("encoding", self.encoding.is_some())?;
        self.check("tags", self.tags.is_some())?;
        self.check("ignore_errors", self.ignore_errors.is_some())?;

        let mut call = String::from(self.signature.name);
        call.push_str("(?");
        for argument in self.signature.arguments {
            match *argument {
                "encoding" if self.encoding.is_some() => call.push_str(", encoding := ?"),
                "ignore_errors" if self.ignore_errors.is_some() => {
                    call.push_str(", ignore_errors := ?")
                }
                "tags" => {
                    if let Some(tags) = &self.tags {
                        // list_value() takes at least one value, so an
                        // empty selection is written as an empty list of
                        // the right type rather than as no argument: the
                        // caller asked for no tags and should get none.
                        if tags.is_empty() {
                            call.push_str(", tags := []::VARCHAR[]");
                        } else {
                            call.push_str(", tags := list_value(");
                            for (at, _) in tags.iter().enumerate() {
                                if at > 0 {
                                    call.push_str(", ");
                                }
                                call.push('?');
                            }
                            call.push(')');
                        }
                    }
                }
                _ => {}
            }
        }
        call.push(')');
        Ok(call)
    }

    /// `SELECT * FROM <call>`.
    pub fn sql(&self) -> Result<String> {
        self.select("*")
    }

    /// `SELECT <projection> FROM <call>`, for a caller that wants columns,
    /// an aggregate or an ordering of its own. The projection is SQL text
    /// the caller writes; the reader's own arguments stay bound.
    pub fn select(&self, projection: &str) -> Result<String> {
        Ok(format!("SELECT {projection} FROM {}", self.call()?))
    }

    /// The values to bind, in the order the placeholders appear.
    pub fn params(&self) -> Vec<Value> {
        let mut params = vec![Value::Text(self.path.clone())];
        for argument in self.signature.arguments {
            match *argument {
                "encoding" => {
                    if let Some(encoding) = &self.encoding {
                        params.push(Value::Text(encoding.clone()));
                    }
                }
                "ignore_errors" => {
                    if let Some(ignore) = self.ignore_errors {
                        params.push(Value::Boolean(ignore));
                    }
                }
                "tags" => {
                    if let Some(tags) = &self.tags {
                        params.extend(tags.iter().cloned().map(Value::Text));
                    }
                }
                _ => {}
            }
        }
        params
    }

    /// Run the call and hand the rows to `f`.
    ///
    /// The statement, its parameters and the rows all have to outlive each
    /// other, which in Rust means they live inside this call rather than
    /// being returned. What comes back is whatever `f` makes of the rows.
    pub fn query<T, F>(&self, connection: &Connection, f: F) -> Result<T>
    where
        F: FnOnce(&mut Rows<'_>) -> Result<T>,
    {
        self.query_select("*", connection, f)
    }

    /// [`Read::query`] over a projection of the caller's choosing.
    pub fn query_select<T, F>(&self, projection: &str, connection: &Connection, f: F) -> Result<T>
    where
        F: FnOnce(&mut Rows<'_>) -> Result<T>,
    {
        let sql = self.select(projection)?;
        let mut statement = connection.prepare(&sql)?;
        let mut rows = statement.query(params_from_iter(self.params()))?;
        f(&mut rows)
    }

    /// How many rows the call produces.
    pub fn count(&self, connection: &Connection) -> Result<u64> {
        let sql = self.select("count(*)")?;
        let mut statement = connection.prepare(&sql)?;
        let count: i64 = statement.query_row(params_from_iter(self.params()), |row| row.get(0))?;
        Ok(count as u64)
    }

    /// The result as Arrow record batches.
    pub fn arrow(
        &self,
        connection: &Connection,
    ) -> Result<Vec<duckdb::arrow::record_batch::RecordBatch>> {
        let sql = self.sql()?;
        let mut statement = connection.prepare(&sql)?;
        let batches = statement
            .query_arrow(params_from_iter(self.params()))?
            .collect();
        Ok(batches)
    }

    /// Materialize the call into a table, so a file is read once and
    /// queried many times.
    ///
    /// `name` is an identifier and cannot be a bound parameter, so it is
    /// quoted rather than bound; the reader's own arguments stay bound as
    /// everywhere else.
    pub fn create_table(&self, connection: &Connection, name: &str) -> Result<()> {
        let sql = format!(
            "CREATE OR REPLACE TABLE \"{}\" AS {}",
            name.replace('"', "\"\""),
            self.sql()?
        );
        let mut statement = connection.prepare(&sql)?;
        statement.execute(params_from_iter(self.params()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bare_path_is_one_parameter() {
        let read = read_marc("bibs.mrc");
        assert_eq!(read.sql().unwrap(), "SELECT * FROM read_marc(?)");
        assert_eq!(read.params(), [Value::Text("bibs.mrc".into())]);
    }

    #[test]
    fn only_the_arguments_that_were_set_are_passed() {
        let read = read_marc("bibs.mrc").ignore_errors(true);
        assert_eq!(
            read.sql().unwrap(),
            "SELECT * FROM read_marc(?, ignore_errors := ?)"
        );
        assert_eq!(
            read.params(),
            [Value::Text("bibs.mrc".into()), Value::Boolean(true)]
        );
    }

    #[test]
    fn every_argument_becomes_a_placeholder() {
        let read = read_marc_subfields("a'b.mrc")
            .encoding("marc8")
            .tags(["245", "650"])
            .ignore_errors(false);
        assert_eq!(
            read.sql().unwrap(),
            "SELECT * FROM read_marc_subfields(?, encoding := ?, \
             tags := list_value(?, ?), ignore_errors := ?)"
        );
        assert_eq!(
            read.params(),
            [
                Value::Text("a'b.mrc".into()),
                Value::Text("marc8".into()),
                Value::Text("245".into()),
                Value::Text("650".into()),
                Value::Boolean(false),
            ]
        );
    }

    #[test]
    fn nothing_a_caller_supplies_reaches_the_sql_text() {
        let read = read_marcxml("'; DROP TABLE t; --").tags(["'; DROP TABLE t; --"]);
        let sql = read.sql().unwrap();
        assert!(!sql.contains("DROP"), "{sql}");
        assert_eq!(read.params().len(), 2);
    }

    #[test]
    fn an_argument_a_reader_does_not_take_is_an_error() {
        let err = read_marcxml("bibs.xml").encoding("utf8").sql().unwrap_err();
        assert!(matches!(
            err,
            Error::NoSuchArgument {
                function: "read_marcxml",
                argument: "encoding"
            }
        ));
        assert!(read_marcjson("b.json").ignore_errors(true).sql().is_err());
        assert!(read_alephseq("b.seq").tags(["245"]).sql().is_ok());
    }

    #[test]
    fn an_empty_tag_selection_is_still_a_selection() {
        let read = read_marcxml("bibs.xml").tags(Vec::<String>::new());
        assert_eq!(
            read.sql().unwrap(),
            "SELECT * FROM read_marcxml(?, tags := []::VARCHAR[])"
        );
        assert_eq!(read.params().len(), 1);
    }

    #[test]
    fn a_projection_rides_on_the_same_bound_call() {
        let read = read_marc("bibs.mrc").tags(["245"]);
        assert_eq!(
            read.select("leader, fields").unwrap(),
            "SELECT leader, fields FROM read_marc(?, tags := list_value(?))"
        );
    }

    #[test]
    fn every_reader_knows_its_own_name() {
        assert_eq!(read_marc("x").function(), "read_marc");
        assert_eq!(read_marc_breaker("x").function(), "read_marc_breaker");
        assert_eq!(read_marcjson("x").function(), "read_marcjson");
        assert_eq!(read_alephseq("x").function(), "read_alephseq");
    }
}
