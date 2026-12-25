/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 19:33:59.024697
+ Revised: 	2026/12/25 19:45:12.191892
*/

//! Adding titles to someone's list as an import does: after those it has, and no more than it
//! holds.

use std::collections::HashSet;

use renar_platform_database::Work;

use crate::limits::MOST_IN_LIST;
use crate::refusal::Refusal;

/// What became of the titles of a list.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Filled {
    /// Added.
    pub added: usize,
    /// Left out because the list is full.
    pub too_many: usize,
    /// Left out because the title was deleted meanwhile.
    pub gone: usize,
}

/// Adds the titles that a list lacks, in their order. The caller holds the list.
pub async fn fill(work: &mut Work, (list, titles): (i32, &[i32])) -> Result<Filled, Refusal> {
    let mut held: HashSet<i32> = work.titles_in_list(list).await?.into_iter().collect();
    let room = MOST_IN_LIST.saturating_sub(held.len());
    let mut lacking = titles.to_vec();
    lacking.retain(|title| held.insert(*title));
    let there: HashSet<i32> = work.hold_titles(&lacking).await?.into_iter().collect();
    let gone = lacking.len() - there.len();
    lacking.retain(|title| there.contains(title));
    let too_many = lacking.len().saturating_sub(room);
    lacking.truncate(room);
    work.fill_list(list, &lacking).await?;
    Ok(Filled {
        added: lacking.len(),
        too_many,
        gone,
    })
}
