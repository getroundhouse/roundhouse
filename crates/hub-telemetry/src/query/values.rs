use duckdb::Statement;
use duckdb::arrow::array::{Array, AsArray, StructArray};
use duckdb::arrow::datatypes::{DataType, Decimal128Type, Schema, TimestampMicrosecondType};
use duckdb::arrow::util::display::array_value_to_string;
use duckdb::core::{LogicalTypeHandle, LogicalTypeId as Id};
use duckdb::types::Value as Parameter;
use protocol::worker::reads::TARGET_ANSWER_BYTES;
use serde_json::{Value, json};

use super::read::QueryError::{self, Parameters, RowTooLarge, UnsupportedType};

const SAFE: i64 = (1 << 53) - 1;

pub(super) fn parameter(value: Value) -> Result<Parameter, QueryError> {
    match value {
        Value::Null => Ok(Parameter::Null),
        Value::Bool(b) => Ok(Parameter::Boolean(b)),
        Value::String(s) => Ok(Parameter::Text(s)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64().filter(|v| (-SAFE..=SAFE).contains(v)) {
                Ok(Parameter::BigInt(i))
            } else if let Some(f) = n.as_f64().filter(|v| v.abs() < 9_007_199_254_740_992.0) {
                Ok(Parameter::Double(f))
            } else {
                Err(Parameters)
            }
        }
        Value::Array(_) | Value::Object(_) => Err(Parameters),
    }
}

pub(super) struct Columns(Vec<(String, Column)>);

// DECIMAL(38,0), HUGEINT and UHUGEINT share one physical Arrow format.
// Keep the executed DuckDB type for nested fields too.
struct Column {
    name: String,
    id: Id,
    children: Vec<Self>,
}

impl Columns {
    pub(super) fn new(statement: &Statement<'_>, schema: &Schema) -> Result<Self, QueryError> {
        schema
            .fields()
            .iter()
            .enumerate()
            .map(|(i, field)| {
                let column = Column::new(&statement.column_logical_type(i), field.data_type(), 0)?;
                Ok((field.name().clone(), column))
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }

    pub(super) fn names(&self) -> Vec<Value> {
        self.0.iter().map(|(name, column)| json!({"name":name,"type":column.name})).collect()
    }

    pub(super) fn row(&self, batch: &StructArray, index: usize) -> Result<Value, QueryError> {
        // Stop expanding a large nested value before allocating a JSON tree
        // for all of it. Pages checks the exact size including JSON escaping.
        let mut remaining = TARGET_ANSWER_BYTES;
        self.0
            .iter()
            .zip(batch.columns())
            .map(|((_, column), data)| column.value(data.as_ref(), index, &mut remaining))
            .collect::<Result<_, _>>()
            .map(Value::Array)
    }
}

impl Column {
    fn new(logical: &LogicalTypeHandle, physical: &DataType, depth: usize) -> Result<Self, QueryError> {
        // Leave room for the MCP envelope inside serde_json's nesting limit.
        if depth >= 100 {
            return Err(UnsupportedType);
        }
        let id = logical.try_id().map_err(|_| UnsupportedType)?;
        let mut children = Vec::new();
        let name = match (id, physical) {
            (Id::List, DataType::List(field)) | (Id::Array, DataType::FixedSizeList(field, _)) => {
                let element = Self::new(&logical.child(0), field.data_type(), depth + 1)?;
                let suffix = if let DataType::FixedSizeList(_, n) = physical { format!("[{n}]") } else { "[]".into() };
                let name = format!("{}{suffix}", element.name);
                children.push(element);
                name
            }
            (Id::Struct, DataType::Struct(fields)) => {
                let mut names = Vec::new();
                for (i, field) in fields.iter().enumerate() {
                    let child = Self::new(&logical.child(i), field.data_type(), depth + 1)?;
                    names.push(format!("{} {}", field.name(), child.name));
                    children.push(child);
                }
                format!("STRUCT({})", names.join(", "))
            }
            (Id::Decimal, _) => format!("DECIMAL({},{})", logical.decimal_width(), logical.decimal_scale()),
            (Id::TimestampS, _) => "TIMESTAMP_S".into(),
            (Id::TimestampMs, _) => "TIMESTAMP_MS".into(),
            (Id::TimestampNs, _) => "TIMESTAMP_NS".into(),
            (Id::TimeNs, _) => "TIME_NS".into(),
            (Id::SqlNull, _) => "NULL".into(),
            (
                Id::Boolean
                | Id::Tinyint
                | Id::Smallint
                | Id::Integer
                | Id::Bigint
                | Id::Hugeint
                | Id::UTinyint
                | Id::USmallint
                | Id::UInteger
                | Id::UBigint
                | Id::UHugeint
                | Id::Float
                | Id::Double
                | Id::Varchar
                | Id::Blob
                | Id::Date
                | Id::Time
                | Id::Timestamp
                | Id::TimestampTZ
                | Id::Interval,
                _,
            ) => format!("{id:?}").to_ascii_uppercase(),
            _ => return Err(UnsupportedType),
        };
        Ok(Self { name, id, children })
    }

    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "use Arrow display for the remaining approved types, including timestamps and decimals"
    )]
    fn value(&self, data: &dyn Array, index: usize, remaining: &mut usize) -> Result<Value, QueryError> {
        *remaining = remaining.checked_sub(1).ok_or(RowTooLarge)?;
        if data.is_null(index) {
            return Ok(Value::Null);
        }
        match data.data_type() {
            DataType::List(_) | DataType::FixedSizeList(..) => {
                let list = if let Some(values) = data.as_list_opt::<i32>() {
                    values.value(index)
                } else {
                    data.as_fixed_size_list_opt().ok_or(UnsupportedType)?.value(index)
                };
                let child = self.children.first().ok_or(UnsupportedType)?;
                if list.len() > *remaining {
                    return Err(RowTooLarge);
                }
                (0..list.len())
                    .map(|i| child.value(list.as_ref(), i, remaining))
                    .collect::<Result<_, _>>()
                    .map(Value::Array)
            }
            DataType::Struct(fields) => {
                let values = data.as_struct();
                let mut object = serde_json::Map::new();
                for ((field, column), child) in fields.iter().zip(values.columns()).zip(&self.children) {
                    *remaining = remaining.checked_sub(field.name().len()).ok_or(RowTooLarge)?;
                    object.insert(field.name().clone(), child.value(column.as_ref(), index, remaining)?);
                }
                Ok(Value::Object(object))
            }
            DataType::Utf8 => {
                let text = data.as_string::<i32>().value(index);
                *remaining = remaining.checked_sub(text.len()).ok_or(RowTooLarge)?;
                Ok(Value::String(text.into()))
            }
            DataType::Binary => hex(data.as_binary::<i32>().value(index), remaining),
            DataType::Boolean => Ok(Value::Bool(data.as_boolean().value(index))),
            // DuckDB stores TIMESTAMPTZ as UTC microseconds. Arrow's display
            // formatter would need a timezone database to resolve the zone name.
            DataType::Timestamp(_, Some(_)) => {
                let times = data.as_primitive_opt::<TimestampMicrosecondType>().ok_or(UnsupportedType)?;
                let at = times.value_as_datetime(index).ok_or(UnsupportedType)?;
                Ok(Value::String(at.and_utc().to_rfc3339()))
            }
            DataType::Decimal128(..) if self.id == Id::UHugeint => {
                let n = data.as_primitive::<Decimal128Type>().value(index);
                Ok(integer(u128::from_ne_bytes(n.to_ne_bytes()).to_string()))
            }
            ty if ty.is_integer() || self.id == Id::Hugeint => {
                Ok(integer(array_value_to_string(data, index).map_err(|_| UnsupportedType)?))
            }
            DataType::Float32 | DataType::Float64 => {
                let text = array_value_to_string(data, index).map_err(|_| UnsupportedType)?;
                serde_json::from_str(&text).map_err(|_| UnsupportedType)
            }
            _ => Ok(Value::String(array_value_to_string(data, index).map_err(|_| UnsupportedType)?)),
        }
    }
}

fn integer(text: String) -> Value {
    if let Ok(value) = text.parse::<i64>()
        && (-SAFE..=SAFE).contains(&value)
    {
        json!(value)
    } else {
        Value::String(text)
    }
}

fn hex(bytes: &[u8], remaining: &mut usize) -> Result<Value, QueryError> {
    use std::fmt::Write as _;
    *remaining = remaining.checked_sub(bytes.len() * 2).ok_or(RowTooLarge)?;
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(hex, "{b:02X}").map_err(|_| UnsupportedType)?;
    }
    Ok(Value::String(hex))
}
