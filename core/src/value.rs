use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Str(String),
    I64(i64),
    F64(f64),
    Bool(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum LogValue {
    Public(Value),
    Private(Value),
    Secret(Value),
}

impl Value {
    pub fn as_display(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            Value::I64(n) => n.to_string(),
            Value::F64(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
        }
    }
}

impl LogValue {
    pub fn inner(&self) -> &Value {
        match self {
            LogValue::Public(v) | LogValue::Private(v) | LogValue::Secret(v) => v,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_renders_scalars() {
        assert_eq!(Value::Str("hi".into()).as_display(), "hi");
        assert_eq!(Value::I64(3).as_display(), "3");
        assert_eq!(Value::Bool(true).as_display(), "true");
    }

    #[test]
    fn inner_value_accessor() {
        let v = LogValue::Private(Value::Str("secret@x.com".into()));
        assert_eq!(v.inner(), &Value::Str("secret@x.com".into()));
    }
}
