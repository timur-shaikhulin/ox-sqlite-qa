// What the stand-in has besides rusqlite 0.44, for projects written for an older one (old_api.py)
pub use inner::*;

pub mod types {
    pub use inner::types::*;
    use inner::Result;

    /// rusqlite's own until 0.43
    pub enum ToSqlOutput<'a> {
        Borrowed(ValueRef<'a>),
        Owned(Value),
        ZeroBlob(u64),
        /// a value that is asked when it is bound
        Late(&'a dyn ToSql),
    }

    impl ToSqlOutput<'_> {
        pub fn assign(&self, to: Assign<'_>) -> Result<()> {
            match self {
                ToSqlOutput::Borrowed(v) => v.to_sql(to),
                ToSqlOutput::Owned(v) => v.to_sql(to),
                ToSqlOutput::ZeroBlob(n) => to.assign_zeroblob(*n),
                ToSqlOutput::Late(v) => v.to_sql(to),
            }
        }
    }

    impl ToSqlOutput<'_> {
        /// The value as SQLite has it
        fn value(&self) -> Value {
            inner::Connection::open_in_memory().unwrap().query_row("SELECT ?1", [self], |r| r.get(0)).unwrap()
        }
    }

    impl PartialEq for ToSqlOutput<'_> {
        fn eq(&self, other: &Self) -> bool {
            self.value() == other.value()
        }
    }

    impl std::fmt::Debug for ToSqlOutput<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            self.value().fmt(f)
        }
    }

    impl ToSql for ToSqlOutput<'_> {
        fn to_sql(&self, to: Assign<'_>) -> Result<()> {
            self.assign(to)
        }
    }

    impl<'a, T: ?Sized> From<&'a T> for ToSqlOutput<'a>
    where
        &'a T: Into<ValueRef<'a>>,
    {
        fn from(t: &'a T) -> Self {
            ToSqlOutput::Borrowed(t.into())
        }
    }

    macro_rules! from_value {
        ($($t:ty)*) => {$(
            impl From<$t> for ToSqlOutput<'_> {
                fn from(t: $t) -> Self {
                    ToSqlOutput::Owned(t.into())
                }
            }
        )*};
    }
    from_value!(String Null bool i8 i16 i32 i64 isize u8 u16 u32 f32 f64 Vec<u8> Value);

    pub trait ToSqlLate {
        fn to_sql_late(&self) -> Result<ToSqlOutput<'_>>;
    }

    impl<T: ToSql> ToSqlLate for T {
        fn to_sql_late(&self) -> Result<ToSqlOutput<'_>> {
            Ok(ToSqlOutput::Late(self))
        }
    }

    impl ToSqlLate for str {
        fn to_sql_late(&self) -> Result<ToSqlOutput<'_>> {
            Ok(self.into())
        }
    }

    impl ToSqlLate for [u8] {
        fn to_sql_late(&self) -> Result<ToSqlOutput<'_>> {
            Ok(self.into())
        }
    }
}
