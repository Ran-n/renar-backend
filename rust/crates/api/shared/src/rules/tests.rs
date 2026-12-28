/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.646486
+ Revised: 	2026/12/28 06:30:07.311831
*/

//! What the rules say, against what pydantic says (`scripts/field_vectors.py`).

use std::collections::BTreeMap;

use renar_model_auth::NameProblem;
use serde_json::{Value, json};

use super::{Choice, Day, Email, Flag, List, Number, Rule, Text, Whole, WrittenMoment};
use crate::Problem;

type Said = Vec<Problem>;

const KINDS: [(&str, u8); 3] = [("film", 0), ("series", 1), ("book", 2)];
const SIDES: [(&str, u8); 2] = [("a", 0), ("b", 1)];

fn said<R: Rule>(rule: &R, given: &Value) -> Said {
    rule.read(given).err().unwrap_or_default()
}

/// The rule for a field that may be null: null itself never reaches it.
fn or_null(rule: &Text, given: &Value) -> Said {
    if given.is_null() {
        Vec::new()
    } else {
        said(&rule.clone().nullable(), given)
    }
}

fn is_plain(name: &str) -> Result<(), String> {
    NameProblem::of(name).map_or(Ok(()), |problem| Err(problem.to_string()))
}

fn is_code(text: &str) -> bool {
    (2..=10).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_lowercase())
}

fn texts(shape: &str, given: &Value) -> Option<Said> {
    let name = Text::trimmed().checked(is_plain).long(3, 50);
    Some(match shape {
        "text" => said(&Text::any().long(2, 3), given),
        "text or null" => or_null(&Text::any().long(2, 3), given),
        "storable" => said(&Text::storable().long(2, 3), given),
        "storable or null" => or_null(&Text::storable().long(2, 3), given),
        "trimmed" => said(&Text::trimmed().long(2, 3), given),
        "trimmed or null" => or_null(&Text::trimmed().long(2, 3), given),
        "one character" => or_null(&Text::trimmed().at_most(1), given),
        "name" => said(&name, given),
        "name or null" => or_null(&name, given),
        "code" => {
            let code = Text::any().at_most(10).like("^[a-z]{2,10}$", is_code);
            said(&code, given)
        }
        "address" => said(&Email, given),
        "storables" => said(&List::counted(Text::storable(), (0, 1)), given),
        _ => return None,
    })
}

fn others(shape: &str, given: &Value) -> Said {
    let number = Number::between(0.5, 10.0);
    match shape {
        "whole" => said(&Whole::any(), given),
        "whole 1 to 5" => said(&Whole::between(1, 5), given),
        "number 0.5 to 10" => said(&number, given),
        "steps of 0.5" => said(&number.in_steps(0.5), given),
        "flag" => said(&Flag, given),
        "kind" => said(&Choice::of(&KINDS), given),
        "side" => said(&Choice::literal(&SIDES), given),
        "day" => said(&Day, given),
        "moment" => said(&WrittenMoment, given),
        "wholes" => said(&List::counted(Whole::any(), (1, 2)), given),
        unknown => panic!("no rule for {unknown}"),
    }
}

#[test]
fn problems_are_told_as_pydantic_tells_them() {
    let recorded = include_str!("../../../../../contract/vectors/fields.json");
    let recorded: BTreeMap<String, Vec<(Value, Value)>> =
        serde_json::from_str(recorded).expect("the vectors");
    let mut differences = Vec::new();
    for (shape, cases) in &recorded {
        for (given, expected) in cases {
            let told = texts(shape, given).unwrap_or_else(|| others(shape, given));
            let told = json!(told);
            if told != *expected {
                differences.push(format!("{shape} {given}: {told}\n    not {expected}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// No field is without limits today; pydantic would let these through.
#[test]
fn a_number_without_limits_is_still_one_to_count_with() {
    for given in ["nan", "inf", "-inf"] {
        let told = json!(said(&Number::any(), &json!(given)));
        assert_eq!(told[0]["type"], "finite_number", "{given}");
    }
    assert!(said(&Number::any(), &json!("-1e300")).is_empty());
}
