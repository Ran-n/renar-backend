/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.458851
+ Revised: 	2026/12/25 15:41:03.966384
*/

//! Yes or no.

use serde_json::Value;

use super::{Rule, wrong};
use crate::Problem;

/// Yes or no, also written `1`, `"on"` or `"Yes"`.
#[derive(Debug, Clone, Copy)]
pub struct Flag;

fn written(text: &str) -> Option<bool> {
    match text.to_ascii_lowercase().as_str() {
        "1" | "true" | "t" | "yes" | "y" | "on" => Some(true),
        "0" | "false" | "f" | "no" | "n" | "off" => Some(false),
        _ => None,
    }
}

impl Rule for Flag {
    type Out = bool;

    fn read(&self, given: &Value) -> Result<bool, Vec<Problem>> {
        let read = match given {
            Value::Bool(flag) => Some(*flag),
            Value::String(text) => written(text),
            Value::Number(number) if number.as_f64() == Some(1.0) => Some(true),
            Value::Number(number) if number.as_f64() == Some(0.0) => Some(false),
            Value::Number(_) => None,
            _ => {
                let msg = "Input should be a valid boolean";
                return wrong(Problem::new("bool_type", msg, given.clone()));
            }
        };
        let msg = "Input should be a valid boolean, unable to interpret input";
        read.ok_or_else(|| vec![Problem::new("bool_parsing", msg, given.clone())])
    }
}
