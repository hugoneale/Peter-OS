//! Companion's own email. It signs in to the user's mailbox at whichever company
//! they use, over an encrypted connection. What is kept on this computer, such as
//! the emails fetched lately, is encrypted and opened only while email is in use.

mod account;
mod door;
mod page;
mod post;
mod providers;
mod read;
mod sign_in;
mod write;

pub use account::{Account, Apps, Company, Safety, Secret, Server, Trouble};
pub use page::{Block, Span};
pub use post::{Answer, Ask, Folder, Folders, Glance, PAGE, Page, Place, Post, check, count_new};
pub use providers::{Found, GOOGLE_STEPS, How, known, look_up, reachable, run_by};
pub use read::{File, Message, Person, people, signs};
pub use sign_in::start as sign_in;
pub use write::{Attachment, Draft};
