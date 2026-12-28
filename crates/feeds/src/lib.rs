//! The weather forecast and the news, fetched only when somebody has asked for
//! them. Everything that comes back is treated as untrusted.

pub mod maps;
pub mod news;
pub mod norway;
pub mod watch;
pub mod weather;

use companion_core::log;
use std::time::Duration;

/// Why something did not come, in words for the user.
pub type Trouble = &'static str;

const NO_ANSWER: Trouble = "I can't reach the internet at the moment. I will try again later.";

fn agent(redirects: u32) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        // A key must never follow a redirect to somewhere else.
        .max_redirects(redirects)
        .user_agent("companion-desktop")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn body(mut answer: ureq::http::Response<ureq::Body>) -> Result<String, Trouble> {
    answer.body_mut().with_config().limit(4_000_000).lossy_utf8(true).read_to_string().inspect_err(log::because("reading an answer from the internet")).map_err(|_| NO_ANSWER)
}
