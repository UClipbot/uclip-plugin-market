//! YAML anchors can expand a small source into a much larger tree.
//! Charge each node and string before allocating the expanded value.
use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_yaml_ng::{Mapping, Value};
use std::fmt;
use uclip_plugin_sdk::PluginError;

pub fn parse(input: &str) -> Result<Value, PluginError> {
    let mut budget = Budget(4 * 1024 * 1024);
    let result = (&mut budget).deserialize(serde_yaml_ng::Deserializer::from_str(input));
    result.map_err(|_| {
        if budget.0 == 0 {
            PluginError::LimitExceeded
        } else {
            PluginError::InvalidInput
        }
    })
}

struct Budget(usize);
impl Budget {
    fn charge<E: Error>(&mut self, bytes: usize) -> Result<(), E> {
        self.0 = self.0.saturating_sub(bytes);
        if self.0 == 0 {
            Err(E::custom("YAML expansion limit"))
        } else {
            Ok(())
        }
    }
}

impl<'de> DeserializeSeed<'de> for &mut Budget {
    type Value = Value;
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<Value, D::Error> {
        self.charge(96)?;
        de.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for &mut Budget {
    type Value = Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a YAML configuration value")
    }
    fn visit_unit<E: Error>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_bool<E: Error>(self, v: bool) -> Result<Value, E> {
        Ok(Value::Bool(v))
    }
    fn visit_i64<E: Error>(self, v: i64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_u64<E: Error>(self, v: u64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Value, E> {
        Ok(Value::from(v))
    }
    fn visit_str<E: Error>(self, v: &str) -> Result<Value, E> {
        self.charge(v.len())?;
        Ok(Value::String(v.into()))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Value, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = seq.next_element_seed(&mut *self)? {
            items.push(item);
        }
        Ok(Value::Sequence(items))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
        let mut out = Mapping::new();
        while let Some(key) = map.next_key_seed(&mut *self)? {
            if !key.is_string() || out.contains_key(&key) {
                return Err(A::Error::custom("expected unique string keys"));
            }
            out.insert(key, map.next_value_seed(&mut *self)?);
        }
        Ok(Value::Mapping(out))
    }
}
