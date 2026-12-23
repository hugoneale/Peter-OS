use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Service {
    pub id: String,
    pub name: String,
    /// Where requests go, up to but not including `/chat/completions`.
    pub address: String,
    pub model: String,
}

impl Service {
    fn new(id: &str, name: &str, address: &str, model: &str) -> Self {
        Self { id: id.into(), name: name.into(), address: address.into(), model: model.into() }
    }

    /// Runs on this computer, so nothing leaves it and no key is needed.
    pub fn is_local(&self) -> bool {
        let Some(rest) = self.address.strip_prefix("http://") else { return false };
        let host = rest.split('/').next().unwrap_or_default();
        let host = host.rsplit_once(':').map_or(host, |(host, _)| host);
        matches!(host, "localhost" | "127.0.0.1" | "[::1]")
    }

    /// Keys and private words are only ever sent over a protected connection.
    pub fn is_safe(&self) -> bool {
        let clean = !self.address.contains(|c: char| c.is_whitespace() || c.is_control() || c == '@' || c == '?' || c == '#');
        let https = self.address.strip_prefix("https://").is_some_and(|rest| rest.contains('.'));
        clean && (https || self.is_local())
    }

    /// The page where somebody can make a key.
    pub fn key_page(&self) -> Option<&'static str> {
        match self.id.as_str() {
            "groq" => Some("https://console.groq.com/keys"),
            "openrouter" => Some("https://openrouter.ai/settings/keys"),
            _ => None,
        }
    }

    pub fn about(&self) -> &'static str {
        match self.id.as_str() {
            "groq" => "Free to start, and very quick",
            "openrouter" => "Many models with one sign-in. Some are free",
            "ollama" => "Private. Runs on this computer with the Ollama app",
            _ => "Added by you",
        }
    }

    /// Groq's usual models can't see, so a picture goes to one that can.
    pub fn use_seeing_model(&mut self) {
        if self.id == "groq" {
            self.model = "qwen/qwen3.8-27b".into();
        }
    }

    pub fn can_sign_in(&self) -> bool {
        self.id == "openrouter"
    }

    pub fn is_built_in(&self) -> bool {
        ["groq", "openrouter", "ollama"].contains(&self.id.as_str())
    }
}

/// The services on offer and which one is in use. Keys are never kept here.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Services {
    pub on: bool,
    pub current: String,
    pub list: Vec<Service>,
    /// Services the user has agreed may receive what they say and type.
    pub agreed: Vec<String>,
    /// The month being counted, such as "2026-12", and questions asked in it.
    pub month: String,
    pub asked: u32,
}

impl Default for Services {
    fn default() -> Self {
        Self {
            on: false,
            current: "groq".into(),
            list: vec![
                Service::new("groq", "Groq", "https://api.groq.com/openai/v1", "openai/gpt-oss-120b"),
                Service::new("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", "openrouter/free"),
                Service::new("ollama", "Ollama", "http://localhost:11434/v1", ""),
            ],
            agreed: Vec::new(),
            month: String::new(),
            asked: 0,
        }
    }
}

impl Services {
    pub fn current(&self) -> Option<&Service> {
        self.list.iter().find(|service| service.id == self.current)
    }

    pub fn current_mut(&mut self) -> Option<&mut Service> {
        self.list.iter_mut().find(|service| service.id == self.current)
    }

    pub fn has_agreed(&self) -> bool {
        self.current().is_some_and(|service| service.is_local() || self.agreed.contains(&agreement(&service.id)))
    }

    /// Adds a service typed in by the user. Returns a plain reason if it can't.
    pub fn add(&mut self, name: &str, address: &str) -> Result<String, &'static str> {
        let (name, mut address) = (name.trim(), address.trim().trim_end_matches('/'));
        if name.is_empty() {
            return Err("Please type a name for it first.");
        }
        address = address.strip_suffix("/chat/completions").unwrap_or(address);
        let number = (1..).find(|n| self.list.iter().all(|s| s.id != format!("added-{n}"))).unwrap_or(1);
        let service = Service::new(&format!("added-{number}"), name, address, "");
        if !service.is_safe() {
            return Err("That address is not safe to use. It should start with https://");
        }
        let id = service.id.clone();
        self.list.push(service);
        self.current.clone_from(&id);
        Ok(id)
    }

    pub fn remove(&mut self, id: &str) {
        self.list.retain(|service| service.id != id || service.is_built_in());
        self.agreed.retain(|agreed| *agreed != agreement(id));
        if self.current().is_none() {
            self.current = "groq".into();
        }
    }

    pub fn count(&mut self, month: String) {
        if self.month != month {
            self.month = month;
            self.asked = 0;
        }
        self.asked += 1;
    }
}

/// The number goes up whenever more may be sent than before, so that everybody
/// is asked again.
pub fn agreement(id: &str) -> String {
    format!("{id}/2")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_protected_addresses_are_accepted() {
        let mut services = Services::default();
        assert!(services.list.iter().all(Service::is_safe));
        for bad in ["http://example.com/v1", "https://", "ftp://example.com", "http://localhost.example.com/v1", "https://a@b.com", "http://127.0.0.1@b.com/"] {
            assert!(services.add("Mine", bad).is_err(), "{bad}");
        }
        let id = services.add("Mine", " https://api.example.com/v1/chat/completions/ ").unwrap();
        assert_eq!(services.current().unwrap().address, "https://api.example.com/v1");
        assert!(!services.has_agreed());
        services.remove(&id);
        services.remove("groq");
        assert_eq!(services.current().unwrap().id, "groq");
    }
}
