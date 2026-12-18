//! Data conversion: round trips, every format pair, the known traps, and fuzzing.

use lightpad::convert::{self, DataFormat, Value, csv, json, toml, xml, yaml};

mod across_formats;
mod json_format;
mod xml_csv_toml;
mod yaml_format;

fn s(x: &str) -> Value {
    Value::Str(x.into())
}

fn n(x: &str) -> Value {
    Value::Num(x.into())
}

fn obj(items: &[(&str, Value)]) -> Value {
    Value::Obj(items.iter().map(|(k, v)| (k.to_string(), v.clone())).collect())
}
