//! Signing in on Google's or Microsoft's own page. The password is typed there
//! and never seen by this program, which is given a pass for email only.

use crate::account::{Apps, Company, Trouble};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use companion_ai::login::{Login, login, part, secret, visit};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{net::TcpListener, time::Duration};

struct Office {
    page: &'static str,
    tokens: &'static str,
    scope: &'static str,
    /// Each company has registered one of these two names for "this computer".
    here: &'static str,
}

fn office(company: Company) -> Office {
    match company {
        Company::Google => Office {
            page: "https://accounts.google.com/o/oauth2/v2/auth",
            tokens: "https://oauth2.googleapis.com/token",
            scope: "https://mail.google.com/",
            here: "127.0.0.1",
        },
        Company::Microsoft => Office {
            page: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            tokens: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
            scope: "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access",
            here: "localhost",
        },
    }
}

fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn page(company: Company, id: &str, address: &str, back: &str, state: &str, verifier: &str) -> String {
    let office = office(company);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
    let parts = [
        ("client_id", id),
        ("redirect_uri", back),
        ("response_type", "code"),
        ("scope", office.scope),
        ("state", state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("login_hint", address),
        // Lets the user pick, when the browser already knows somebody else.
        ("prompt", if company == Company::Google { "consent" } else { "select_account" }),
    ];
    let query: Vec<String> = parts.iter().map(|(name, value)| format!("{name}={}", encode(value))).collect();
    format!("{}?{}", office.page, query.join("&"))
}

/// The answer from a finished sign-in is a token to keep in the account.
pub fn start(company: Company, address: &str, apps: &Apps, wake: impl Fn() + Send + 'static) -> Result<Login, &'static str> {
    const TROUBLE: &str = "I could not start signing in. Please try again.";
    if !apps.knows(company) {
        return Err("Signing in on that page is not set up yet.");
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| TROUBLE)?;
    listener.set_nonblocking(true).map_err(|_| TROUBLE)?;
    let port = listener.local_addr().map_err(|_| TROUBLE)?.port();
    let back = format!("http://{}:{port}", office(company).here);
    let (verifier, state) = secret().zip(secret()).ok_or(TROUBLE)?;
    let id = match company {
        Company::Google => &apps.google_id,
        Company::Microsoft => &apps.microsoft_id,
    };
    let page = page(company, id.trim(), address, &back, &state, &verifier);
    let accept = move |request: &str| visit(request, "").filter(|visit| part(visit, "state") == Some(&state));
    let apps = apps.clone();
    Ok(login(page, listener, wake, accept, move |visit| {
        let code = part(&visit, "code").ok_or("You did not finish signing in, so nothing has changed.")?;
        let answer = ask(company, &apps, &[("grant_type", "authorization_code"), ("code", code), ("code_verifier", &verifier), ("redirect_uri", &back)]);
        let answer = answer.map_err(|_| "They did not finish signing you in. Please try again.")?;
        answer["refresh_token"].as_str().map(str::to_owned).ok_or("They did not finish signing you in. Please try again.")
    }))
}

fn ask(company: Company, apps: &Apps, parts: &[(&str, &str)]) -> Result<Value, Trouble> {
    let office = office(company);
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .max_redirects(0)
        .user_agent("desktop-assistant")
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut form: Vec<(&str, &str)> = parts.to_vec();
    match company {
        Company::Google => {
            form.push(("client_id", apps.google_id.trim()));
            if !apps.google_secret.trim().is_empty() {
                form.push(("client_secret", apps.google_secret.trim()));
            }
        }
        Company::Microsoft => {
            form.push(("client_id", apps.microsoft_id.trim()));
            form.push(("scope", office.scope));
        }
    }
    let away = |_| Trouble::Offline(company.name().into());
    let mut answer = agent.post(office.tokens).send_form(form).map_err(away)?;
    let status = answer.status().as_u16();
    let body: Value = answer.body_mut().read_json().map_err(away)?;
    match status {
        200 => Ok(body),
        // Only this one means that the user has to do something.
        400 | 401 if matches!(body["error"].as_str(), Some("invalid_grant" | "interaction_required")) => Err(Trouble::SignInAgain(company)),
        _ => Err(Trouble::Other(String::new())),
    }
}

pub(crate) struct Pass {
    pub word: String,
    pub seconds: u64,
    /// Microsoft gives a new token each time, and the old one stops working.
    pub refresh: Option<String>,
}

pub(crate) fn pass(company: Company, refresh: &str, apps: &Apps) -> Result<Pass, Trouble> {
    let answer = ask(company, apps, &[("grant_type", "refresh_token"), ("refresh_token", refresh)])?;
    Ok(Pass {
        word: answer["access_token"].as_str().ok_or(Trouble::SignInAgain(company))?.to_owned(),
        seconds: answer["expires_in"].as_u64().unwrap_or(3000),
        refresh: answer["refresh_token"].as_str().filter(|new| *new != refresh).map(str::to_owned),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_asks_for_email_only() {
        let page = page(Company::Google, "id", "jean@gmail.com", "http://127.0.0.1:5000", "s", "v");
        assert!(page.starts_with("https://accounts.google.com/o/oauth2/v2/auth?client_id=id&redirect_uri=http%3A%2F%2F127.0.0.1%3A5000&"));
        assert!(page.contains("scope=https%3A%2F%2Fmail.google.com%2F&") && page.contains("code_challenge_method=S256") && page.contains("login_hint=jean%40gmail.com"));
        assert!(start(Company::Google, "jean@gmail.com", &Apps::default(), || {}).is_err());
    }
}
