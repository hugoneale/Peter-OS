//! Signing in with ChatGPT, for people with a Plus or Pro plan.
//!
//! OpenAI allows this in open-source programs and ones that run on the user's
//! own computer. A paid program needs their agreement first. The rules are at
//! <https://developers.openai.com/siwc/token-sharing-open-source>.

use crate::{
    agent, keys,
    login::{Login, Visit, login, part, secret, visit},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{fs, net::TcpListener, path::Path, sync::Mutex, time::SystemTime};

pub const ID: &str = "chatgpt";
const ISSUER: &str = "https://auth.openai.com";
const TOKENS: &str = "https://auth.openai.com/api/accounts/oauth/token";
const FOR: &str = "https://api.openai.com/v1";
const NEW: &str = "dynamic_agent_client";
const USE_PLAN: &str = "chatgpt.tokens.use.direct";

/// What OpenAI calls this copy of the program. It is not secret.
#[derive(Serialize, Deserialize, Default)]
struct Registration {
    host: String,
    client: Option<String>,
}

impl Registration {
    fn load(folder: &Path) -> Option<Self> {
        let path = folder.join("chatgpt.json");
        if let Some(known) = fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok()) {
            return Some(known);
        }
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).ok()?;
        id[6] = id[6] & 0x0f | 0x40;
        id[8] = id[8] & 0x3f | 0x80;
        let hex: String = id.iter().map(|byte| format!("{byte:02x}")).collect();
        let host = format!("urn:uuid:{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]);
        let new = Self { host, client: None };
        new.save(folder);
        Some(new)
    }

    fn save(&self, folder: &Path) {
        let _ = fs::create_dir_all(folder);
        let _ = fs::write(folder.join("chatgpt.json"), serde_json::to_vec(self).unwrap_or_default());
    }
}

/// Kept where a key would be kept.
#[derive(Serialize, Deserialize, Clone)]
struct Pass {
    client: String,
    access: String,
    refresh: String,
    /// Seconds since 1970.
    until: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn start(folder: &Path, wake: impl Fn() + Send + 'static) -> Result<Login, &'static str> {
    const TROUBLE: &str = "I could not start signing in. Please try again.";
    let registration = Registration::load(folder).ok_or(TROUBLE)?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|_| TROUBLE)?;
    listener.set_nonblocking(true).map_err(|_| TROUBLE)?;
    let back = format!("http://127.0.0.1:{}/auth/callback", listener.local_addr().map_err(|_| TROUBLE)?.port());
    let [verifier, state, nonce] = [secret(), secret(), secret()].map(Option::unwrap_or_default);
    if verifier.is_empty() || state.is_empty() || nonce.is_empty() {
        return Err(TROUBLE);
    }
    let mut parts = vec![
        ("client_id", registration.client.as_deref().unwrap_or(NEW).to_owned()),
        ("ext_agent_host_id", registration.host.clone()),
        ("response_type", "code".into()),
        ("redirect_uri", back.clone()),
        ("scope", format!("openid profile email offline_access resource.invoke {USE_PLAN}")),
        ("resource", FOR.into()),
        ("state", state.clone()),
        ("nonce", nonce.clone()),
        ("code_challenge_method", "S256".into()),
        ("code_challenge", URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier))),
    ];
    if registration.client.is_none() {
        parts.push(("agent_name_hint", "Companion Desktop".into()));
    }
    let query: Vec<String> = parts.iter().map(|(name, value)| format!("{name}={}", encode(value))).collect();
    let page = format!("{ISSUER}/api/accounts/authorize?{}", query.join("&"));
    let folder = folder.to_owned();
    let accept = move |request: &str| visit(request, "auth/callback").filter(|visit| part(visit, "state") == Some(&state));
    Ok(login(page, listener, wake, accept, move |visit| finish(registration, &folder, &visit, &back, &verifier, &nonce)))
}

fn finish(mut registration: Registration, folder: &Path, visit: &Visit, back: &str, verifier: &str, nonce: &str) -> Result<String, &'static str> {
    const TROUBLE: &str = "ChatGPT did not finish signing you in. Please try again.";
    let known = registration.client.take();
    let client = known.as_deref().or_else(|| part(visit, "client_id")).filter(|client| *client != NEW).map(str::to_owned);
    let (Some(client), Some(code)) = (client, part(visit, "code")) else {
        // A registration that no longer works must not be tried for ever.
        if part(visit, "error").is_some_and(|error| error != "access_denied") {
            registration.save(folder);
        }
        return Err("You did not finish signing in, so nothing has changed.");
    };
    if part(visit, "client_id").is_some_and(|returned| returned != client) {
        return Err(TROUBLE);
    }
    let answer = tokens(&[
        ("grant_type", "authorization_code"),
        ("client_id", &client),
        ("code", code),
        ("code_verifier", verifier),
        ("redirect_uri", back),
        ("resource", FOR),
    ]);
    let Ok((200, answer)) = answer else {
        registration.save(folder);
        return Err(TROUBLE);
    };
    if !is_for_us(answer["id_token"].as_str().unwrap_or_default(), &client, nonce) {
        return Err(TROUBLE);
    }
    let scopes = answer["scope"].as_str().or_else(|| part(visit, "scope")).unwrap_or_default();
    if !scopes.split(' ').any(|scope| scope == USE_PLAN) {
        return Err("Your ChatGPT plan can't be used by other programs. It needs to be Plus or Pro, and you need to say yes when it asks.");
    }
    let pass = pass(&answer, &client, None).ok_or(TROUBLE)?;
    registration.client = Some(client);
    registration.save(folder);
    remember(&pass);
    serde_json::to_string(&pass).map_err(|_| TROUBLE)
}

fn tokens(form: &[(&str, &str)]) -> Result<(u16, Value), ureq::Error> {
    let mut answer = agent().post(TOKENS).send_form(form.iter().copied())?;
    let code = answer.status().as_u16();
    Ok((code, answer.body_mut().read_json().unwrap_or(Value::Null)))
}

/// The ID came straight from OpenAI over a protected connection, so what is
/// left to check is that it was made for this program and this sign-in.
fn is_for_us(token: &str, client: &str, nonce: &str) -> bool {
    let claims = token.split('.').nth(1).and_then(|part| URL_SAFE_NO_PAD.decode(part.trim_end_matches('=')).ok());
    let Some(claims) = claims.and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok()) else { return false };
    let audience = claims["aud"] == client || claims["aud"].as_array().is_some_and(|all| all.iter().any(|one| one == client));
    claims["iss"].as_str().is_some_and(|issuer| issuer.trim_end_matches('/') == ISSUER)
        && audience
        && claims["nonce"] == nonce
        && claims["exp"].as_u64().is_some_and(|until| until > now())
}

fn pass(answer: &Value, client: &str, old: Option<&Pass>) -> Option<Pass> {
    Some(Pass {
        client: client.to_owned(),
        access: answer["access_token"].as_str()?.to_owned(),
        refresh: answer["refresh_token"].as_str().map(str::to_owned).or_else(|| old.map(|old| old.refresh.clone()))?,
        until: now() + answer["expires_in"].as_u64().unwrap_or(600),
    })
}

/// Each pass can be renewed only once, so the newest one is held here for
/// everybody who asks.
static NEWEST: Mutex<Option<Pass>> = Mutex::new(None);

fn remember(pass: &Pass) {
    *NEWEST.lock().unwrap_or_else(|broken| broken.into_inner()) = Some(pass.clone());
}

/// The words that open the door today, renewing them first if they are old.
/// Gives nothing if the user has to sign in again.
pub fn current(folder: &Path, saved: &str) -> Option<String> {
    let mut newest = NEWEST.lock().unwrap_or_else(|broken| broken.into_inner());
    let pass = match newest.take() {
        Some(pass) => pass,
        None => serde_json::from_str(saved).ok()?,
    };
    if pass.until > now() + 120 {
        return Some(newest.insert(pass).access.clone());
    }
    let form = [("grant_type", "refresh_token"), ("client_id", &*pass.client), ("refresh_token", &*pass.refresh), ("resource", FOR)];
    match tokens(&form) {
        Ok((200, answer)) => {
            let fresh = self::pass(&answer, &pass.client, Some(&pass))?;
            let _ = keys::save(folder, ID, &serde_json::to_string(&fresh).ok()?);
            Some(newest.insert(fresh).access.clone())
        }
        Ok((400..=499, _)) => None,
        // The internet may be off. The old one is still good for renewing.
        _ => Some(newest.insert(pass).access.clone()),
    }
}

/// Signs out at OpenAI too, as well as it can.
pub fn sign_out(saved: &str) {
    let newest = NEWEST.lock().unwrap_or_else(|broken| broken.into_inner()).take();
    let Some(pass) = newest.or_else(|| serde_json::from_str(saved).ok()) else { return };
    let end = || {
        let about: Value = agent().get(format!("{ISSUER}/.well-known/openid-configuration")).call().ok()?.body_mut().read_json().ok()?;
        let address = about["revocation_endpoint"].as_str().filter(|address| address.starts_with("https://auth.openai.com/"))?;
        agent().post(address).send_form([("token", &*pass.refresh), ("token_type_hint", "refresh_token"), ("client_id", &*pass.client)]).ok()
    };
    end();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sign_in_page_is_made_and_checked() {
        let dir = std::env::temp_dir().join(format!("companion-chatgpt-{}", std::process::id()));
        let login = start(&dir, || {}).unwrap();
        assert!(login.page.starts_with("https://auth.openai.com/api/accounts/authorize?client_id=dynamic_agent_client&ext_agent_host_id=urn%3Auuid%3A"));
        assert!(login.page.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A") && login.page.contains("%2Fauth%2Fcallback"));
        assert_eq!(Registration::load(&dir).unwrap().host, Registration::load(&dir).unwrap().host);
        fs::remove_dir_all(dir).unwrap();

        let token = |claims: Value| format!("x.{}.y", URL_SAFE_NO_PAD.encode(claims.to_string()));
        let good = json!({"iss": ISSUER, "aud": ["me"], "nonce": "n", "exp": now() + 60});
        assert!(is_for_us(&token(good.clone()), "me", "n"));
        assert!(!is_for_us(&token(good.clone()), "other", "n") && !is_for_us(&token(good), "me", "old"));
        assert!(!is_for_us(&token(json!({"iss": ISSUER, "aud": "me", "nonce": "n", "exp": 5})), "me", "n") && !is_for_us("", "me", "n"));
    }

    #[test]
    fn a_pass_that_is_still_good_is_used() {
        let pass = Pass { client: "me".into(), access: "door".into(), refresh: "r".into(), until: now() + 1000 };
        let saved = serde_json::to_string(&pass).unwrap();
        assert_eq!(current(Path::new("/nowhere"), &saved).as_deref(), Some("door"));
        assert_eq!(current(Path::new("/nowhere"), "").as_deref(), Some("door"), "the newest is remembered");
    }
}
