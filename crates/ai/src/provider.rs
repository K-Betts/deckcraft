//! The four providers, their addresses and default models.

/// Where a conversation goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Provider {
    /// LM Studio's server on this computer (OpenAI-compatible).
    LmStudio,
    /// Ollama on this computer (its OpenAI-compatible endpoint).
    Ollama,
    /// Google's Gemini API with an AI Studio key (free tier).
    Gemini,
    /// Anthropic's Claude API with a key (pay as you go).
    Claude,
}

impl Provider {
    pub const ALL: [Provider; 4] = [Provider::LmStudio, Provider::Ollama, Provider::Gemini, Provider::Claude];

    /// The id saved in settings and used by commands.
    pub fn id(self) -> &'static str {
        match self {
            Provider::LmStudio => "lmstudio",
            Provider::Ollama => "ollama",
            Provider::Gemini => "gemini",
            Provider::Claude => "claude",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Provider::LmStudio => "LM Studio",
            Provider::Ollama => "Ollama",
            Provider::Gemini => "Gemini",
            Provider::Claude => "Claude",
        }
    }

    /// Runs on this computer: nothing leaves it.
    pub fn is_local(self) -> bool {
        matches!(self, Provider::LmStudio | Provider::Ollama)
    }

    /// The default address. Cloud providers' addresses are fixed: a key is only ever sent there.
    pub fn default_url(self) -> &'static str {
        match self {
            Provider::LmStudio => "http://localhost:1234/v1",
            Provider::Ollama => "http://localhost:11434/v1",
            Provider::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Provider::Claude => "https://api.anthropic.com/v1",
        }
    }

    /// The default model; empty for a local server means the first model it has loaded.
    pub fn default_model(self) -> &'static str {
        match self {
            Provider::LmStudio | Provider::Ollama => "",
            Provider::Gemini => "gemini-3.5-flash-lite",
            Provider::Claude => "claude-sonnet-5-5",
        }
    }
}

/// One request's settings.
#[derive(Clone, PartialEq, Eq)]
pub struct Config {
    pub provider: Provider,
    /// Base URL; for cloud providers always [`Provider::default_url`].
    pub base_url: String,
    pub model: String,
    /// The API key (cloud providers), read from the keychain just before sending.
    pub key: Option<String>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("key", &self.key.as_ref().map(|_| "<hidden>"))
            .finish()
    }
}

impl Config {
    /// The settings for `provider`: a local URL is checked ([`check_local_url`]); a cloud
    /// provider always uses its own address.
    pub fn new(provider: Provider, url: &str, model: &str) -> Result<Self, String> {
        let base_url = if provider.is_local() {
            check_local_url(if url.trim().is_empty() { provider.default_url() } else { url })?
        } else {
            provider.default_url().to_string()
        };
        let model = if model.trim().is_empty() { provider.default_model() } else { model.trim() };
        Ok(Config { provider, base_url, model: model.to_string(), key: None })
    }
}

/// A local provider's address must be on this computer: `http://localhost`, `127.0.0.1` or
/// `[::1]`, any port and path. Returns it without a trailing `/`.
pub fn check_local_url(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url.strip_prefix("http://").ok_or_else(|| format!("“{url}” must start with http:// and be on this computer"))?;
    let host_port = rest.split('/').next().unwrap_or("");
    let host = if let Some(v6) = host_port.strip_prefix('[') {
        v6.split(']').next().map(|h| format!("[{h}]")).unwrap_or_default()
    } else {
        host_port.split(':').next().unwrap_or("").to_string()
    };
    if host_port.contains('@') || !matches!(host.to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        return Err(format!("“{url}” is not on this computer: a local model's address must be localhost, 127.0.0.1 or [::1]"));
    }
    Ok(url.to_string())
}
