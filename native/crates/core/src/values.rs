//! Macros that turn the lists in `enums.rs` and `rows.rs` into types.

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::py;

/// How a column value looks in an API answer.
pub trait ToJson {
    fn to_json(&self) -> Value;
}

macro_rules! plain_json {
    ($($type:ty),*) => {$(
        impl ToJson for $type {
            fn to_json(&self) -> Value { Value::from(self.clone()) }
        }
    )*};
}
plain_json!(bool, i32, f64, String, Value);

impl ToJson for DateTime<Utc> {
    fn to_json(&self) -> Value {
        Value::String(py::json_time(*self))
    }
}

impl<T: ToJson> ToJson for Option<T> {
    fn to_json(&self) -> Value {
        self.as_ref().map_or(Value::Null, ToJson::to_json)
    }
}

macro_rules! text_enum {
    ($name:ident { $($variant:ident = $text:literal,)* }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum $name { $($variant),* }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),*];

            pub fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),* }
            }

            pub fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$variant),)* _ => None }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let text = String::deserialize(d)?;
                Self::parse(&text).ok_or_else(|| {
                    serde::de::Error::custom(format!("unknown {}: {text}", stringify!($name)))
                })
            }
        }

        impl crate::values::ToJson for $name {
            fn to_json(&self) -> serde_json::Value { self.as_str().into() }
        }

        impl<'a> postgres::types::FromSql<'a> for $name {
            fn from_sql(
                _: &postgres::types::Type,
                raw: &'a [u8],
            ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
                let text = std::str::from_utf8(raw)?;
                Self::parse(text)
                    .ok_or_else(|| format!("unknown {}: {text}", stringify!($name)).into())
            }
            fn accepts(kind: &postgres::types::Type) -> bool {
                matches!(kind.kind(), postgres::types::Kind::Enum(_))
            }
        }

        impl postgres::types::ToSql for $name {
            fn to_sql(
                &self,
                _: &postgres::types::Type,
                out: &mut postgres::types::private::BytesMut,
            ) -> Result<postgres::types::IsNull, Box<dyn std::error::Error + Sync + Send>> {
                out.extend_from_slice(self.as_str().as_bytes());
                Ok(postgres::types::IsNull::No)
            }
            fn accepts(kind: &postgres::types::Type) -> bool {
                matches!(kind.kind(), postgres::types::Kind::Enum(_))
            }
            postgres::types::to_sql_checked!();
        }
    };
}
pub(crate) use text_enum;

macro_rules! table {
    ($name:ident, $table:literal, { $($field:ident: $type:ty,)* }) => {
        #[derive(Clone, Debug)]
        pub struct $name {
            /// Zero until `insert` sets it.
            pub id: i32,
            $(pub $field: $type,)*
        }

        impl $name {
            pub const TABLE: &'static str = $table;
            pub const COLUMNS: &'static [&'static str] = &["id", $(stringify!($field)),*];

            pub fn from_row(row: &postgres::Row) -> crate::Result<Self> {
                Ok(Self { id: row.try_get("id")?, $($field: row.try_get(stringify!($field))?,)* })
            }

            /// Every row matching `rest`, such as `"WHERE request_id = $1 ORDER BY id"`.
            pub fn select(
                s: &mut crate::Session,
                rest: &str,
                params: &[&(dyn postgres::types::ToSql + Sync)],
            ) -> crate::Result<Vec<Self>> {
                let sql = format!("SELECT {} FROM {} {rest}", Self::COLUMNS.join(", "), $table);
                s.query(&sql, params)?.iter().map(Self::from_row).collect()
            }

            pub fn find(s: &mut crate::Session, id: i32) -> crate::Result<Option<Self>> {
                Ok(Self::select(s, "WHERE id = $1", &[&id])?.pop())
            }

            fn value(&self, column: &str) -> Option<&(dyn postgres::types::ToSql + Sync)> {
                match column { $(stringify!($field) => Some(&self.$field),)* _ => None }
            }

            /// Add the row and set its new `id`.
            pub fn insert(&mut self, s: &mut crate::Session) -> crate::Result<()> {
                self.id = s.insert($table, &Self::COLUMNS[1..], &[$(&self.$field),*])?;
                Ok(())
            }

            /// Save only the named columns, so a second writer keeps its changes to the others.
            /// `updated_at` moves by itself where the table has it.
            pub fn update(&self, s: &mut crate::Session, columns: &[&str]) -> crate::Result<()> {
                let values: Vec<_> = columns
                    .iter()
                    .map(|c| self.value(c).unwrap_or_else(|| panic!("no column {c} in {}", $table)))
                    .collect();
                s.update($table, self.id, columns, &values, Self::COLUMNS.contains(&"updated_at"))
            }

            /// The named fields as an API answer shows them. An unknown field becomes null.
            pub fn json(&self, fields: &[&str]) -> serde_json::Map<String, serde_json::Value> {
                use crate::values::ToJson;
                fields.iter().map(|&field| (field.to_string(), match field {
                    "id" => self.id.to_json(),
                    $(stringify!($field) => self.$field.to_json(),)*
                    _ => serde_json::Value::Null,
                })).collect()
            }
        }
    };
}
pub(crate) use table;
