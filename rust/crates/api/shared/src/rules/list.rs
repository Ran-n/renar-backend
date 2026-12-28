/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 15:36:21.517708
+ Revised: 	2026/12/28 04:43:52.467906
*/

//! Lists.

use serde_json::Value;

use super::{Rule, check_count, wrong};
use crate::Problem;

/// A list whose every part fits one rule.
#[derive(Debug, Clone)]
pub struct List<R> {
    each: R,
    counts: (usize, usize),
}

impl<R> List<R> {
    /// Any number of them.
    #[must_use]
    pub const fn of(each: R) -> Self {
        Self::counted(each, (0, usize::MAX))
    }

    /// At least and at most so many.
    #[must_use]
    pub const fn counted(each: R, counts: (usize, usize)) -> Self {
        Self { each, counts }
    }
}

impl<R: Rule> Rule for List<R> {
    type Out = Vec<R::Out>;

    fn read(&self, given: &Value) -> Result<Self::Out, Vec<Problem>> {
        self.take(&mut given.clone())
    }

    fn take(&self, given: &mut Value) -> Result<Self::Out, Vec<Problem>> {
        let Value::Array(parts) = &*given else {
            let msg = "Input should be a valid list";
            return wrong(Problem::new("list_type", msg, &*given));
        };
        let (count, (least, most)) = (parts.len(), self.counts);
        // Too many is said before what is wrong with each, too few after.
        check_count(("List", count), (0, most), given)?;
        let (mut read, mut problems) = (Vec::with_capacity(count), Vec::new());
        let parts = given.as_array_mut().into_iter().flatten();
        for (place, part) in parts.enumerate() {
            match self.each.take(part) {
                Ok(value) => read.push(value),
                Err(found) => problems.extend(found.into_iter().map(|one| one.under(place))),
            }
        }
        if problems.is_empty() {
            check_count(("List", count), (least, usize::MAX), given)?;
            Ok(read)
        } else {
            Err(problems)
        }
    }
}
