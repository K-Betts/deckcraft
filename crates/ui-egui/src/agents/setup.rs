//! What Preferences › AI Integrations copies for each AI app: the few lines that make that app run
//! the `deckcraft-cli mcp` beside this DeckCraft. DeckCraft only copies them to the clipboard; it
//! never writes another app's configuration (those files are the person's, and often hold other
//! servers). Formats checked against each app's documentation on 2026-12-10:
//!
//! - Claude Desktop: `mcpServers` in `claude_desktop_config.json` (modelcontextprotocol.io,
//!   "Connect to local MCP servers"); quit and reopen Claude after saving.
//! - Claude Code: `claude mcp add [options] <name> -- <command> [args...]` (code.claude.com, MCP);
//!   `--scope user` makes it available in every project.
//! - LM Studio: `mcp.json` in Cursor's `mcpServers` notation (lmstudio.ai, MCP), opened from
//!   Program › Install › Edit mcp.json.
//! - Gemini CLI: `mcpServers` in `~/.gemini/settings.json` (gemini-cli, docs/tools/mcp-server.md).

use std::path::Path;

use serde_json::{Value, json};

/// The name DeckCraft's server is given in each app's configuration.
pub const SERVER_NAME: &str = "deckcraft";

/// The AI apps Preferences has setup for: `(id, label)`.
pub const CLIENTS: [(&str, &str); 4] =
    [("claude-desktop", "Claude Desktop"), ("claude-code", "Claude Code"), ("lm-studio", "LM Studio"), ("gemini-cli", "Gemini CLI")];

/// What to copy for one AI app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// The app's name.
    pub label: &'static str,
    /// Where the text goes, in words.
    pub place: &'static str,
    /// The text to copy.
    pub text: String,
}

/// The setup for `client` (an id from [`CLIENTS`]) that runs `cli mcp`.
pub fn setup(client: &str, cli: &Path) -> Result<Setup, String> {
    let cli = cli.to_string_lossy().into_owned();
    let entry = json!({ "mcpServers": { SERVER_NAME: { "command": cli, "args": ["mcp"] } } });
    let pretty = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
    let (label, place, text) = match client {
        "claude-desktop" => (
            "Claude Desktop",
            "Claude › Settings › Developer › Edit Config (~/Library/Application Support/Claude/claude_desktop_config.json): add the \"deckcraft\" entry inside \"mcpServers\", save, then quit and reopen Claude",
            pretty(&entry),
        ),
        "claude-code" => (
            "Claude Code",
            "Run once in Terminal; --scope user makes DeckCraft available in every project",
            format!("claude mcp add --transport stdio --scope user {SERVER_NAME} -- {} mcp", shell_quote(&cli)),
        ),
        "lm-studio" => (
            "LM Studio",
            "LM Studio › Program › Install › Edit mcp.json (~/.lmstudio/mcp.json): add the \"deckcraft\" entry inside \"mcpServers\" and save",
            pretty(&entry),
        ),
        "gemini-cli" => (
            "Gemini CLI",
            "~/.gemini/settings.json: add the \"deckcraft\" entry inside \"mcpServers\" (keep your other settings), save, then restart gemini",
            pretty(&entry),
        ),
        other => {
            let known: Vec<&str> = CLIENTS.iter().map(|(id, _)| *id).collect();
            return Err(format!("no setup for `{other}` ({})", known.join(", ")));
        }
    };
    Ok(Setup { label, place, text })
}

/// `text` as one shell word: unchanged when it holds only safe characters, else in single quotes.
fn shell_quote(text: &str) -> String {
    let safe = !text.is_empty() && text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+:,@%".contains(c));
    if safe { text.to_string() } else { format!("'{}'", text.replace('\'', r"'\''")) }
}

/// The `deckcraft-cli` beside the running app (`Contents/MacOS` in the Mac app, the build folder
/// in a development build), when it is there.
pub fn cli_beside(exe: &Path) -> Option<std::path::PathBuf> {
    let exe = std::fs::canonicalize(exe).unwrap_or_else(|_| exe.to_path_buf());
    let name = if cfg!(windows) { "deckcraft-cli.exe" } else { "deckcraft-cli" };
    let cli = exe.parent()?.join(name);
    cli.is_file().then_some(cli)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const CLI: &str = "/Applications/DeckCraft.app/Contents/MacOS/deckcraft-cli";

    // The JSON setups are the `mcpServers` shape each app reads, naming the CLI by its full path.
    #[test]
    fn json_setups_run_the_cli_with_mcp() {
        for client in ["claude-desktop", "lm-studio", "gemini-cli"] {
            let s = setup(client, Path::new(CLI)).unwrap();
            let v: Value = serde_json::from_str(&s.text).unwrap();
            assert_eq!(v, json!({"mcpServers": {"deckcraft": {"command": CLI, "args": ["mcp"]}}}), "{client}");
            assert!(!s.place.is_empty());
        }
    }

    // Claude Code's command puts the server after `--`, and quotes a path with spaces.
    #[test]
    fn claude_code_command_quotes_the_path() {
        let s = setup("claude-code", Path::new(CLI)).unwrap();
        assert_eq!(s.text, format!("claude mcp add --transport stdio --scope user deckcraft -- {CLI} mcp"));
        let spaced = setup("claude-code", Path::new("/Users/me/My Apps/deckcraft-cli")).unwrap();
        assert!(spaced.text.ends_with("-- '/Users/me/My Apps/deckcraft-cli' mcp"), "{}", spaced.text);
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn unknown_clients_are_refused_with_the_list() {
        let e = setup("chatgpt", Path::new(CLI)).unwrap_err();
        assert!(e.contains("claude-desktop") && e.contains("gemini-cli"), "{e}");
    }
}
