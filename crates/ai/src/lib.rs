//! Talks to an AI service of the user's choice. Most speak the same common
//! language, so a new one needs only an address, a key and a model. Claude and
//! OpenAI have their own, which is turned into the common one.
//!
//! Nothing in this crate can act on the computer. It returns words, or the name
//! of one of a few fixed actions, and the program decides what to do with them.

mod chat;
pub mod chatgpt;
mod claude;
pub mod keys;
pub mod ideas;
pub mod links;
pub mod login;
mod openai;
mod services;
pub mod tools;

pub use chat::{Call, Conversation, Problem, Reply, ask, models};
pub use services::{Service, Services, agreement};

use std::time::Duration;

fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        // A key must never follow a redirect to somewhere else.
        .max_redirects(0)
        .user_agent("desktop-assistant")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(45)))
        .build()
        .into()
}
