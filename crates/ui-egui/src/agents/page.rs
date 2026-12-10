//! Preferences › AI Integrations in the maths edition, which has no ArtCraft Launcher: the switch
//! *Let AI apps use DeckCraft* (off by default), where the link stands, the folders agents may
//! use, the setup each AI app needs (copied, never written into the app's own configuration), and
//! what a cloud AI app gets to see.
//!
//! The switch and the Copy buttons run commands (`app.agents {letAiApps}`, `app.aiSetup {client,
//! copy}`) from [`crate::dialogs::preferences`]'s pump, so they take effect at once, like the
//! commands an agent or a test runs. The folders and the closed-app choice stay in the
//! Preferences draft and are saved by Apply or OK, like upstream's page.

use std::path::PathBuf;
use std::time::Duration;

use craft::automation::agents::WhenAppClosed;
use craft::host::PickRequest;
use craft::theme::variant::Tone;
use craft::ui::buttons::Button;
use craft::ui::choice::Checkbox;
use craft::ui::contract::{Bind, Entry, Props as _, Show as _, ShowContainer as _};
use craft::ui::display::{Shade, Text};
use craft::ui::form::Field;
use craft::ui::layout_components::Row;
use craft::ui::patterns::preferences::{PathSetting, SettingsDraft};
use craft::ui::pickers::Select;
use egui::Ui;
use serde_json::{Value, json};

use super::PAGE;
use super::setup::CLIENTS;
use crate::SlideApp;

/// The purpose Browse… files its folder picks under (as upstream's page).
const PICK_PURPOSE: &str = "agents";

/// What the page shows of the link, refreshed by Preferences' pump every pass.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AiPage {
    /// *Let AI apps use DeckCraft* is on.
    pub on: bool,
    /// The port the window listens on for agents.
    pub port: Option<u16>,
    /// Why agents can't connect.
    pub problem: Option<String>,
    /// How long ago an AI app's last request arrived, while it counts as connected.
    pub connected: Option<Duration>,
    /// The `deckcraft-cli` AI apps run.
    pub cli: Option<PathBuf>,
    /// The folder used when no folder is set.
    pub default_folder: Option<PathBuf>,
}

/// The page's state for `app`; `None` when the window lets no agents in.
pub(crate) fn snapshot(app: &SlideApp) -> Option<AiPage> {
    let agents = app.agents.as_ref()?;
    let status = agents.status();
    Some(AiPage {
        on: agents.own_switch(),
        port: status.port,
        problem: status.problem.as_ref().map(ToString::to_string),
        connected: agents.connected_since(),
        cli: agents.cli().map(std::path::Path::to_path_buf),
        default_folder: agents.default_folder.clone(),
    })
}

/// The status line: off, a problem, listening, or an app connected.
pub(crate) fn status_text(page: &AiPage) -> (String, Tone) {
    if !page.on {
        return ("Off: no AI app can use DeckCraft.".into(), Tone::Neutral);
    }
    if let Some(problem) = &page.problem {
        return (format!("AI apps can't connect: {problem}"), Tone::Bad);
    }
    match (page.port, page.connected) {
        (Some(_), Some(ago)) => (format!("An AI app is connected (last request {}s ago).", ago.as_secs()), Tone::Good),
        (Some(port), None) => (format!("On: waiting for an AI app (listening on this Mac only, 127.0.0.1:{port})."), Tone::Accent),
        (None, _) => ("Starting…".into(), Tone::Neutral),
    }
}

/// What a cloud AI app sees, shown on the page.
pub(crate) const PRIVACY: &str = "What an AI app can see: every presentation open in DeckCraft, and the files in the folders below. \
Cloud AI apps (Claude, Gemini, ChatGPT…) send what they read to their company's servers. \
Don't open decks with pupil names, marks or photos while a cloud AI app is connected: close them first, \
or use a local model (for example LM Studio) for those.";

/// Draws the page. Edits to the folders and the closed-app choice go into `draft` (returns whether
/// it changed); the switch and the Copy buttons are returned in `actions` as `(method, params)`.
pub(crate) fn show(ui: &mut Ui, page: &AiPage, draft: &mut SettingsDraft, actions: &mut Vec<(&'static str, Value)>) -> bool {
    let mut changed = false;
    Text::new(tl!(
        "Let AI apps such as Claude, LM Studio or Gemini CLI make and edit slides in DeckCraft through the Model Context Protocol (MCP). Only programs on this Mac can connect."
    ))
    .shade(Shade::Muted)
    .show(ui);

    let mut on = page.on;
    let flipped = Checkbox::new(Bind::bound(&mut on)).label(tl!("Let AI apps use DeckCraft")).show(ui).events.landed().cloned();
    if let Some(next) = flipped.filter(|next| *next != page.on) {
        actions.push(("app.agents", json!({ "letAiApps": next })));
    }
    let (status, tone) = status_text(page);
    Text::new(status).tone(tone).show(ui);

    ui.add_space(8.0);
    let default = page.default_folder.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "none".into());
    for (name, label) in [("readRoot", "Folder AI apps can open from"), ("writeRoot", "Folder AI apps can save to")] {
        let key = format!("{PAGE}.{name}");
        changed |= PathSetting::new(tl!(label), &key, draft, PickRequest::folder(PICK_PURPOSE)).placeholder(default.clone()).show(ui).changed;
    }
    let closed_key = format!("{PAGE}.whenAppClosed");
    let current = draft.get::<String>(&closed_key).and_then(|name| WhenAppClosed::parse(&name)).unwrap_or(WhenAppClosed::Launch);
    let choices: Vec<Entry<WhenAppClosed>> = WhenAppClosed::ALL
        .into_iter()
        .map(|choice| {
            let label = match choice {
                WhenAppClosed::Launch => "Open DeckCraft",
                WhenAppClosed::Headless => "Work without a window",
                WhenAppClosed::Error => "Ask to open DeckCraft",
            };
            Entry::new(choice, tl!(label).to_string())
        })
        .collect();
    let mut picked = None;
    Field::new(tl!("When an AI app asks while DeckCraft is closed")).id_salt("ai-closed").show(ui, |ui, _| {
        picked =
            Select::new(tl!("When DeckCraft is closed").to_string(), Bind::given(current), &choices).id_salt("ai-closed").show(ui).value().copied();
    });
    if let Some(picked) = picked.filter(|picked| *picked != current) {
        draft.set(&closed_key, &picked.name());
        changed = true;
    }

    ui.add_space(8.0);
    Text::new(tl!("Connect an AI app")).show(ui);
    match &page.cli {
        Some(cli) => {
            Text::new(format!("{} {} mcp", tl!("Each copies a setup that runs"), cli.display())).shade(Shade::Muted).show(ui);
            Row::new().show(ui, |ui, _| {
                Text::new(tl!("Copy setup for:")).show(ui);
                for (id, label) in CLIENTS {
                    if Button::new(label).show(ui).clicks > 0 {
                        actions.push(("app.aiSetup", json!({ "client": id, "copy": true })));
                    }
                }
            });
            Text::new(tl!(
                "Paste it into that app's settings yourself (DeckCraft never changes them), then restart the AI app. Claude Desktop: Settings › Developer › Edit Config."
            ))
            .shade(Shade::Muted)
            .show(ui);
        }
        None => {
            Text::new(tl!("There is no deckcraft-cli beside this DeckCraft, so AI apps have nothing to run. Install DeckCraft again to add it."))
                .tone(Tone::Bad)
                .show(ui);
        }
    }

    ui.add_space(8.0);
    Text::new(tl!(PRIVACY)).tone(Tone::Warn).show(ui);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    // The status names each state the teacher can be in.
    #[test]
    fn status_says_off_waiting_connected_or_why_not() {
        let mut page = AiPage::default();
        assert!(status_text(&page).0.starts_with("Off"));
        page.on = true;
        page.port = Some(5000);
        assert!(status_text(&page).0.contains("waiting"));
        page.connected = Some(Duration::from_secs(3));
        assert!(status_text(&page).0.contains("connected"));
        page.problem = Some("port taken".into());
        assert!(status_text(&page).0.contains("port taken"));
    }
}
