/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:34:00.335797
+ Revised: 	2026/12/25 19:45:12.948715
*/

//! What an import left out, counted by reason.

/// The reasons, in the order they first came up, each with how often it did.
#[derive(Debug, Default)]
pub struct Tally(Vec<(String, usize)>);

impl Tally {
    /// Counts one more.
    pub fn drop_one(&mut self, reason: &str) {
        self.drop_some(reason, 1);
    }

    /// Counts some more.
    pub fn drop_some(&mut self, reason: &str, count: usize) {
        if count == 0 {
            return;
        }
        match self.0.iter_mut().find(|(known, _)| known == reason) {
            Some((_, known)) => *known += count,
            None => self.0.push((reason.to_owned(), count)),
        }
    }

    /// Writes it to the log in one line, if there is anything. `what` says what it was left out of.
    pub fn log(&self, user: i32, what: &str) {
        if self.0.is_empty() {
            return;
        }
        let each: Vec<String> = self
            .0
            .iter()
            .map(|(reason, count)| format!("{count} {reason}"))
            .collect();
        let all = each.join(", ");
        tracing::warn!("import for user_id={user} left out of the {what}: {all}");
    }
}
