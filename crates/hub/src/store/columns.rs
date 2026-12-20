//! A statement's list and each reader's name for a column come from one declaration, so removing or renaming a column
//! fails to compile where it's read. `clippy.toml` refuses rusqlite's reads by number: a query of one value is read
//! with [`OneValue::read`], and a reply whose columns SQLite fixes, such as a `PRAGMA`'s, is read by number with an
//! `#[expect]` that says which it is.

use std::error::Error;
use std::fmt;

use rusqlite::Row;
use rusqlite::types::{FromSql, Type, ValueRef};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Column {
    index: usize,
    name: &'static str,
}

impl Column {
    /// Only [`columns!`] makes one, so a column's place is always the one its declaration gives it.
    pub(crate) const fn declared(index: usize, name: &'static str) -> Self {
        Self { index, name }
    }

    pub(super) fn name(self) -> &'static str {
        self.name
    }
}

pub(crate) trait Columns {
    const LIST: &'static str;
    /// The columns without those a read adds after them, such as an event's raw line.
    const ROW: &'static str;
    /// Where a list read after it starts.
    const COUNT: usize;
}

pub(crate) trait At: Copy {
    fn index(self) -> usize;
    fn unreadable(self, kind: Type, error: Box<dyn Error + Send + Sync>) -> rusqlite::Error;
}

impl At for Column {
    fn index(self) -> usize {
        self.index
    }

    fn unreadable(self, kind: Type, error: Box<dyn Error + Send + Sync>) -> rusqlite::Error {
        rusqlite::Error::FromSqlConversionFailure(self.index, kind, Box::new(Unreadable { column: self.name, error }))
    }
}

/// The one value a query reads, such as `SELECT rev FROM accounts WHERE id = ?`, whose read sits beside it with no
/// order to keep, so it has no declaration. A reader takes no bare number, so a query of several values declares them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OneValue;

impl OneValue {
    /// Reads the one value, passed to a query in place of a closure: `conn.query_row(sql, params, OneValue::read)`.
    pub(crate) fn read<T: FromSql>(row: &Row<'_>) -> rusqlite::Result<T> {
        row.at(Self)
    }
}

impl At for OneValue {
    fn index(self) -> usize {
        0
    }

    fn unreadable(self, kind: Type, error: Box<dyn Error + Send + Sync>) -> rusqlite::Error {
        rusqlite::Error::FromSqlConversionFailure(0, kind, error)
    }
}

pub(crate) trait ByColumn {
    fn at<T: FromSql>(&self, column: impl At) -> rusqlite::Result<T>;
    /// Borrowed from the row rather than copied.
    fn borrowed_at(&self, column: Column) -> rusqlite::Result<ValueRef<'_>>;
}

#[expect(
    clippy::disallowed_methods,
    reason = "this is where a reader reads a declared column or a query's one value, at the place its declaration gives"
)]
impl ByColumn for Row<'_> {
    fn at<T: FromSql>(&self, column: impl At) -> rusqlite::Result<T> {
        self.get(column.index())
    }

    fn borrowed_at(&self, column: Column) -> rusqlite::Result<ValueRef<'_>> {
        self.get_ref(column.index)
    }
}

#[derive(Debug)]
pub(super) struct Unreadable {
    pub(super) column: &'static str,
    error: Box<dyn Error + Send + Sync>,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "can't read the column {}: {}", self.column, self.error)
    }
}

impl Error for Unreadable {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.error)
    }
}

/// A column is its name, or its name and the SQL that selects it, such as `id = "p.id"`. A second group, after `then`,
/// is what a read adds after the row's own columns. `at(first)` gives the columns where the list starts at `first`, for
/// a list read after another.
///
/// `written as` names a second struct for a statement that writes the row's own columns and those after `with`, which
/// the row has and this doesn't read. A write gives every value by its column's name, and binds them in the
/// declaration's order.
macro_rules! columns {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident {
            $($column:ident $(= $sql:literal)?),+ $(,)?
        }
        $(then {
            $($added:ident $(= $added_sql:literal)?),+ $(,)?
        })?
        $(written as $values:ident $(with { $($with:ident),+ $(,)? })? $(, $updatable:ident)?)?
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug)]
        $vis struct $name {
            $($vis $column: $crate::store::columns::Column,)+
            $($($vis $added: $crate::store::columns::Column,)+)?
        }

        impl $crate::store::columns::Columns for $name {
            const LIST: &'static str = $crate::store::columns::columns!(
                @join $($crate::store::columns::columns!(@sql $column $(= $sql)?)),+
                $($(, $crate::store::columns::columns!(@sql $added $(= $added_sql)?))+)?
            );
            const ROW: &'static str = $crate::store::columns::columns!(
                @join $($crate::store::columns::columns!(@sql $column $(= $sql)?)),+
            );
            const COUNT: usize = [$(stringify!($column),)+ $($(stringify!($added),)+)?].len();
        }

        impl $name {
            $vis const fn at(first: usize) -> Self {
                use $crate::store::columns::Column;
                #[expect(non_camel_case_types, reason = "each is a column's name, as the declaration spells it")]
                enum Index {
                    $($column,)+
                    $($($added,)+)?
                }
                Self {
                    $($column: Column::declared(first + Index::$column as usize, stringify!($column)),)+
                    $($($added: Column::declared(first + Index::$added as usize, stringify!($added)),)+)?
                }
            }
        }

        $crate::store::columns::columns!(@values $vis $name [$($column),+] [$($values)?] [$($($($with),+)?)?] [$($($updatable)?)?]);
    };
    (@values $vis:vis $name:ident [$($column:ident),+] [] [] []) => {};
    (@values $vis:vis $name:ident [$($column:ident),+] [$values:ident] [$($with:ident),*] [$($updatable:ident)?]) => {
        #[doc = concat!("The value a write gives each column of [`", stringify!($name), "`]'s row.")]
        $vis struct $values<'a> {
            $($vis $column: &'a dyn rusqlite::ToSql,)+
            $($vis $with: &'a dyn rusqlite::ToSql,)*
        }

        impl<'a> $values<'a> {
            /// The columns, then a `?` for each.
            $vis const INSERT: &'static str = concat!(
                "(",
                $crate::store::columns::columns!(@join $(stringify!($column)),+ $(, stringify!($with))*),
                ") VALUES (",
                $crate::store::columns::columns!(
                    @join $($crate::store::columns::columns!(@place $column)),+
                    $(, $crate::store::columns::columns!(@place $with))*
                ),
                ")",
            );

            $vis fn params(self) -> impl rusqlite::Params {
                rusqlite::params_from_iter([$(self.$column,)+ $(self.$with,)*])
            }
        }

        $crate::store::columns::columns!(@updatable $vis $values [$($column),+] [$($updatable)?]);
    };
    (@updatable $vis:vis $values:ident [$($column:ident),+] []) => {};
    (@updatable $vis:vis $values:ident [$($column:ident),+] [updatable]) => {
        #[cfg(any(test, feature = "testing"))]
        impl<'a> $values<'a> {
            $vis const UPDATE_SET: &'static str =
                $crate::store::columns::columns!(@join $(concat!(stringify!($column), " = ?")),+);

            $vis fn update_params(self, where_id: &'a dyn rusqlite::ToSql) -> impl rusqlite::Params {
                rusqlite::params_from_iter([$(self.$column,)+ where_id])
            }
        }
    };
    (@join $first:expr $(, $rest:expr)*) => {
        concat!($first $(, ", ", $rest)*)
    };
    (@sql $column:ident) => {
        stringify!($column)
    };
    (@sql $column:ident = $sql:literal) => {
        $sql
    };
    (@place $column:ident) => {
        "?"
    };
}
pub(crate) use columns;

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use rusqlite::types::Type;
    use serde::Deserialize;

    use super::super::database::text_at;
    use super::{ByColumn, Columns, OneValue, Unreadable};

    /// A closed set with no variant for what it doesn't know, so a status it doesn't list can't be read.
    #[derive(Debug, Deserialize, PartialEq)]
    #[serde(rename_all = "snake_case")]
    enum Status {
        Idle,
    }

    columns! {
        struct Sample {
            id,
            number,
            status,
        } then {
            doubled = "number * 2",
            label = "upper(status)",
        }
        written as SampleValues with { note }
    }

    /// Its rows as [`SampleValues`] writes them, into a table whose columns are in another order.
    fn sample() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE samples (status TEXT, note TEXT, id TEXT, number INTEGER)").unwrap();
        let insert = format!("INSERT INTO samples {}", SampleValues::INSERT);
        for (id, number, status) in [("a", 21, "idle"), ("b", 1, "no such status")] {
            let values = SampleValues { id: &id, number: &number, status: &status, note: &format!("{id}'s") };
            conn.execute(&insert, values.params()).unwrap();
        }
        conn
    }

    #[test]
    fn a_declaration_gives_its_list_and_a_place_for_each_name() {
        assert_eq!(Sample::LIST, "id, number, status, number * 2, upper(status)");
        assert_eq!(Sample::ROW, "id, number, status");
        assert_eq!(Sample::COUNT, 5);
        assert_eq!(SampleValues::INSERT, "(id, number, status, note) VALUES (?, ?, ?, ?)");

        let conn = sample();
        let c = Sample::at(0);
        let read = conn
            .query_row(&format!("SELECT {} FROM samples WHERE id = 'a'", Sample::LIST), [], |row| {
                Ok((
                    row.at::<String>(c.id)?,
                    row.at::<i64>(c.number)?,
                    row.at::<i64>(c.doubled)?,
                    text_at::<Status>(row, c.status)?,
                    row.at::<String>(c.label)?,
                ))
            })
            .unwrap();
        assert_eq!(read, ("a".to_owned(), 21, 42, Status::Idle, "IDLE".to_owned()));

        // Each value a write gave by name is in its column, in the table's own order.
        #[expect(clippy::disallowed_methods, reason = "it reads the table in its own order on purpose")]
        let stored: (String, String, String, i64) = conn
            .query_row("SELECT * FROM samples WHERE id = 'a'", [], |row| {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
            })
            .unwrap();
        assert_eq!(stored, ("idle".to_owned(), "a's".to_owned(), "a".to_owned(), 21));

        // The same list after a column the query adds, as a list read after another is.
        let c = Sample::at(1);
        let shifted = conn
            .query_row(&format!("SELECT 'first', {} FROM samples WHERE id = 'a'", Sample::LIST), [], |row| {
                Ok((row.at::<String>(c.id)?, row.at::<String>(c.label)?))
            })
            .unwrap();
        assert_eq!(shifted, ("a".to_owned(), "IDLE".to_owned()));

        // A query of one value, which has no declaration.
        let number: i64 = conn.query_row("SELECT number FROM samples WHERE id = 'a'", [], OneValue::read).unwrap();
        assert_eq!(number, 21);
    }

    #[test]
    fn what_a_column_cant_read_is_an_error_that_names_it() {
        let c = Sample::at(0);

        let error = sample()
            .query_row(&format!("SELECT {} FROM samples WHERE id = 'b'", Sample::LIST), [], |row| {
                text_at::<Status>(row, c.status)
            })
            .unwrap_err();

        let rusqlite::Error::FromSqlConversionFailure(index, Type::Text, error) = error else {
            panic!("expected a conversion failure, got {error:?}");
        };
        assert_eq!(index, 2);
        assert_eq!(error.downcast_ref::<Unreadable>().unwrap().column, "status");
    }
}
