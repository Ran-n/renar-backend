/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/25 16:28:08.246191
+ Revised: 	2026/12/25 19:45:11.422743
*/

//! What an import puts back into an account and what an export reads out of it.
//!
//! An import never overwrites: it adds what an account lacks, so the same file twice changes
//! nothing. Its rows keep the dates and grades their file gives them, which is why it doesn't go
//! through the statements the app's own taps use.

mod comments;
mod entries;
mod export_jobs;
mod exported;
mod exported_library;
mod exported_social;
mod import_jobs;
mod lists;
mod pictures;
mod social;
mod watches;

pub use comments::RestoredComment;
pub use entries::{Indexed, Restored};
pub use export_jobs::ExportJob;
pub use exported::{
    ExportedAccount, ExportedBadge, ExportedNotification, ExportedStreak, NamedPicture, Reaction,
    Report, RequestsOfPath, TitleName,
};
pub use exported_library::{ExportedAuthor, ExportedEntry, ExportedStatus, ExportedWatch, OfEntry};
pub use exported_social::{ExportedComment, ExportedList, ExportedListItem, ExportedReview};
pub use import_jobs::ImportJob;
pub use lists::SameName;
pub use pictures::{EntryPictures, OwnPictures};
pub use social::RestoredReview;
pub use watches::{EventKey, RestoredWatch};
