//! Agents in the open window: the link follows the launcher's switch, agent requests and the input
//! they queue stay inside the agent folders, and agents can't change the agent settings.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use craft::automation::agents::{AgentSettings, AgentSwitch, CONNECTION_FILE, read_connection};
use craft::automation::client::ControlClient;
use craft::host::NoPickFiles;
use deckcraft_engine::file_access::{self, AutomationRoots};
use serde_json::{Value, json};

use super::Agents;
use crate::SlideApp;
use crate::confined_files::ConfinedFiles;
use crate::test_harness::harness_with;

type Harness = egui_kittest::Harness<'static, SlideApp>;

/// A test's folder with `settings` (the app's settings folder), `in` (the read folder, with
/// `a.deckcraft`), `out` (the write folder) and `outside` (with `b.deckcraft`).
fn folders(tag: &str) -> PathBuf {
    let base = std::env::temp_dir().join(format!("dc-ui-agents-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    for d in ["settings", "in", "out", "outside"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    let mut session = deckcraft_engine::Session::with_new();
    for path in [base.join("in/a.deckcraft"), base.join("outside/b.deckcraft")] {
        session.execute("file.save", &json!({"path": s(path)})).unwrap();
    }
    base
}

fn s(p: PathBuf) -> String {
    p.to_string_lossy().into_owned()
}

/// A window with the desktop's (confined) file service whose agents link follows `switch`, with
/// `in` and `out` as the agent folders; the settings it saves land in the returned list.
fn window_with_agents(base: &Path, switch: AgentSwitch) -> (Harness, Arc<Mutex<Vec<AgentSettings>>>) {
    let mut harness = harness_with(
        deckcraft_engine::Session::new(),
        crate::Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0),
        |platform| platform.host = platform.host.clone().with_files(Arc::new(ConfinedFiles::new(Arc::new(NoPickFiles::default())))),
    );
    let mut settings = AgentSettings::default();
    settings.read_root = s(base.join("in"));
    settings.write_root = s(base.join("out"));
    let saved = Arc::new(Mutex::new(Vec::new()));
    let into = saved.clone();
    let save: super::SaveFn = Box::new(move |settings| {
        into.lock().unwrap().push(settings.clone());
        Ok(())
    });
    let agents = Agents::new(Some(base.join("settings")), "DeckCraft test".into(), switch, settings, save).with_default_folder(None);
    harness.state_mut().with_agents(agents);
    harness.run_steps(2);
    (harness, saved)
}

/// An agent's client of the window's link, authenticated with the token the connection file names.
fn agent_client(base: &Path, harness: &Harness) -> ControlClient {
    let port = harness.state().agents.as_ref().and_then(|a| a.status().port).expect("the link listens while the switch allows it");
    let connection = read_connection(&base.join("settings")).unwrap().expect("the connection file is published");
    assert_eq!(connection.port, port);
    let token = std::fs::read_to_string(&connection.token_file).unwrap();
    ControlClient::connect(([127, 0, 0, 1], port).into(), token.trim()).unwrap()
}

/// One request from an agent's client through the link's server, answered by the window's frames.
fn agent_request(harness: &mut Harness, client: &mut Option<ControlClient>, method: &str, params: Value) -> Result<Value, String> {
    let mut c = client.take().expect("a connected client");
    let method = method.to_owned();
    let call = std::thread::spawn(move || {
        let r = c.call(&method, params);
        (c, r)
    });
    for _ in 0..2000 {
        if call.is_finished() {
            break;
        }
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    let (c, r) = call.join().unwrap();
    *client = Some(c);
    r
}

// With the launcher's switch naming DeckCraft, the window serves agents on loopback and publishes
// where; their requests open and save only inside the agent folders, the window's own file
// service included, while the person is not confined.
#[test]
fn agents_reach_the_window_only_inside_the_agent_folders() {
    let base = folders("on");
    let (mut harness, _) = window_with_agents(&base, AgentSwitch::fixed(true, true));
    let mut client = Some(agent_client(&base, &harness));

    let inside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("in/a.deckcraft"))}));
    assert!(inside.is_ok(), "{inside:?}");
    let outside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("outside/b.deckcraft"))}));
    assert!(outside.as_ref().is_err_and(|e| e.contains("outside the read roots")), "{outside:?}");
    let exported = agent_request(&mut harness, &mut client, "app.export", json!({"path": s(base.join("outside/a.pdf"))}));
    assert!(exported.as_ref().is_err_and(|e| e.contains("outside the write roots")), "{exported:?}");
    // `ui.render` writes through the window's file service, not an engine command.
    let rendered = agent_request(&mut harness, &mut client, "ui.render", json!({"path": s(base.join("outside/a.png"))}));
    assert!(rendered.is_err(), "{rendered:?}");
    let rendered = agent_request(&mut harness, &mut client, "ui.render", json!({"path": s(base.join("out/a.png"))}));
    assert!(rendered.is_ok(), "{rendered:?}");
    assert!(!base.join("outside/a.pdf").exists() && !base.join("outside/a.png").exists());
    // The person at the keyboard opens what they like.
    assert!(harness.state_mut().run("file.open", json!({"path": s(base.join("outside/b.deckcraft"))})).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

// A shortcut an agent presses fires its command in a later pass, still held to the agent folders:
// Save on a presentation the person opened from elsewhere is refused and leaves its file alone.
#[test]
fn input_an_agent_queues_stays_inside_the_agent_folders() {
    let base = folders("input");
    let (mut harness, _) = window_with_agents(&base, AgentSwitch::fixed(true, true));
    let theirs = base.join("outside/b.deckcraft");
    let before = std::fs::read(&theirs).unwrap();
    harness.state_mut().run("file.open", json!({"path": s(theirs.clone())})).unwrap();
    harness.state_mut().run("slide.new", json!({})).unwrap();
    harness.run_steps(2);
    let mut client = Some(agent_client(&base, &harness));
    let pressed = agent_request(&mut harness, &mut client, "ui.key", json!({"key": "S", "command": true}));
    assert!(pressed.is_ok(), "{pressed:?}");
    harness.run_steps(4);
    assert_eq!(std::fs::read(&theirs).unwrap(), before, "the agent's Save must not write outside the agent folders");
    assert!(harness.state().agent_scope().is_none(), "once the input is handled, the person's own input is not confined");
    let _ = std::fs::remove_dir_all(&base);
}

// With the switch off, nothing listens and no connection file is published.
#[test]
fn with_the_switch_off_nothing_listens() {
    let base = folders("off");
    let (harness, _) = window_with_agents(&base, AgentSwitch::fixed(true, false));
    assert!(harness.state().control.is_none());
    assert_eq!(harness.state().agents.as_ref().and_then(|a| a.status().port), None);
    assert!(!base.join("settings").join(CONNECTION_FILE).exists());
    let _ = std::fs::remove_dir_all(&base);
}

// `app.agents` saves the person's settings, refuses unknown keys, and refuses every change from a
// confined request: agents can't widen their own folders.
#[test]
fn app_agents_saves_and_agents_cannot_change_it() {
    let base = folders("prefs");
    let (mut harness, saved) = window_with_agents(&base, AgentSwitch::fixed(true, false));
    let app = harness.state_mut();
    let r = super::command(app, &json!({"whenAppClosed": "headless"})).unwrap();
    assert_eq!(r["settings"]["whenAppClosed"], "headless");
    assert_eq!(saved.lock().unwrap().len(), 1);
    assert!(super::command(app, &json!({"port": 7})).is_err());
    assert!(super::command(app, &json!({"controlPort": 70000})).is_err());
    let roots = AutomationRoots::new(&[base.join("in")], &[base.join("out")]).unwrap().unwrap();
    let widened = file_access::confine(Some(&roots), || super::command(app, &json!({"readRoot": s(base.clone())})));
    assert!(widened.is_err_and(|e| e.contains("can't change the agent settings")));
    assert_eq!(saved.lock().unwrap().len(), 1, "nothing more was saved");
    // Reading them is fine.
    assert!(file_access::confine(Some(&roots), || super::command(app, &json!({}))).is_ok());
    let _ = std::fs::remove_dir_all(&base);
}

/// A window like [`window_with_agents`] with the maths edition's switch saved as `on`, no launcher
/// flag, and `cli` as the `deckcraft-cli` beside it; the switch values it saves land in the list.
fn window_with_own_switch(base: &Path, on: bool, cli: Option<PathBuf>) -> (Harness, Arc<Mutex<Vec<bool>>>) {
    let mut harness = harness_with(
        deckcraft_engine::Session::with_new(),
        crate::Services::default(),
        egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0),
        |platform| platform.host = platform.host.clone().with_files(Arc::new(ConfinedFiles::new(Arc::new(NoPickFiles::default())))),
    );
    let mut settings = AgentSettings::default();
    settings.read_root = s(base.join("in"));
    settings.write_root = s(base.join("out"));
    let switched = Arc::new(Mutex::new(Vec::new()));
    let into = switched.clone();
    let save_switch: super::SaveSwitchFn = Box::new(move |on| {
        into.lock().unwrap().push(on);
        Ok(())
    });
    let agents = Agents::new(Some(base.join("settings")), "DeckCraft test".into(), AgentSwitch::fixed(false, false), settings, Box::new(|_| Ok(())))
        .with_default_folder(None)
        .with_own_switch(on, save_switch)
        .with_cli(cli);
    harness.state_mut().with_agents(agents);
    harness.run_steps(2);
    (harness, switched)
}

// Without a launcher, Let AI apps use DeckCraft decides: off (the default) nothing listens; on, the
// window serves agents inside the agent folders and says one is connected once it has asked
// something; off again stops it. Agents can't switch it themselves.
#[test]
fn the_own_switch_lets_ai_apps_in_without_the_launcher() {
    let base = folders("own");
    let (mut harness, switched) = window_with_own_switch(&base, false, None);
    assert_eq!(harness.state().agents.as_ref().and_then(|a| a.status().port), None, "off by default: nothing listens");
    assert!(!base.join("settings").join(CONNECTION_FILE).exists());

    let r = super::command(harness.state_mut(), &json!({"letAiApps": true})).unwrap();
    assert_eq!((r["letAiApps"].as_bool(), r["allowed"].as_bool()), (Some(true), Some(true)));
    assert_eq!(*switched.lock().unwrap(), [true]);
    harness.run_steps(2);
    assert!(!harness.state().agents.as_ref().unwrap().connected_since().is_some(), "no app has asked anything yet");
    let mut client = Some(agent_client(&base, &harness));
    let outside = agent_request(&mut harness, &mut client, "app.open", json!({"path": s(base.join("outside/b.deckcraft"))}));
    assert!(outside.is_err_and(|e| e.contains("outside the read roots")), "agents stay in the agent folders");
    assert!(harness.state().agents.as_ref().unwrap().connected_since().is_some(), "an app is connected");
    let flip = agent_request(&mut harness, &mut client, "app.agents", json!({"letAiApps": false}));
    assert!(flip.is_err_and(|e| e.contains("can't change the agent settings")));
    assert_eq!(switched.lock().unwrap().len(), 1, "the agent changed nothing");
    assert!(super::command(harness.state_mut(), &json!({"letAiApps": "yes"})).is_err());

    super::command(harness.state_mut(), &json!({"letAiApps": false})).unwrap();
    harness.run_steps(2);
    assert_eq!(harness.state().agents.as_ref().and_then(|a| a.status().port), None, "switched off: nothing listens");
    assert!(!base.join("settings").join(CONNECTION_FILE).exists(), "and the connection file is gone");
    let _ = std::fs::remove_dir_all(&base);
}

// `app.aiSetup` gives each AI app's setup for the CLI beside the app and copies it when asked;
// without a CLI it says what to do.
#[test]
fn ai_setup_copies_each_apps_setup() {
    use craft::ui::runtime::commands::ClipboardHandle;
    let base = folders("setup");
    let cli = base.join("deckcraft-cli");
    let (mut harness, _) = window_with_own_switch(&base, false, Some(cli.clone()));
    let ctx = harness.ctx.clone();
    for (client, _) in super::setup::CLIENTS {
        let r = super::setup_command(harness.state_mut(), &ctx, &json!({"client": client})).unwrap();
        assert!(r["text"].as_str().unwrap().contains(&s(cli.clone())), "{client}: {r}");
        assert_eq!(r["copied"], false);
    }
    let r = super::setup_command(harness.state_mut(), &ctx, &json!({"client": "claude-desktop", "copy": true})).unwrap();
    assert_eq!(r["copied"], true);
    let copied = ClipboardHandle::of(&ctx).read_text().unwrap().unwrap();
    assert!(copied.contains("\"mcpServers\"") && copied.contains("\"mcp\""), "{copied}");
    assert!(super::setup_command(harness.state_mut(), &ctx, &json!({"client": "nope"})).is_err());
    assert!(super::setup_command(harness.state_mut(), &ctx, &json!({"client": "claude-code", "path": "/x"})).is_err());

    let (mut bare, _) = window_with_own_switch(&base, false, None);
    let ctx = bare.ctx.clone();
    let e = super::setup_command(bare.state_mut(), &ctx, &json!({"client": "claude-desktop"})).unwrap_err();
    assert!(e.contains("no deckcraft-cli"), "{e}");
    let _ = std::fs::remove_dir_all(&base);
}

// The person switches AI apps on and copies a setup on Preferences › AI Integrations itself.
#[test]
fn preferences_page_switches_ai_apps_on_and_copies_a_setup() {
    use craft::ui::runtime::commands::ClipboardHandle;
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable as _;
    let base = folders("page");
    let (mut harness, switched) = window_with_own_switch(&base, false, Some(base.join("deckcraft-cli")));
    harness.state_mut().open_dialog("preferences", json!({"page": super::PAGE}));
    harness.run_steps(4);
    harness.get_by_label("Let AI apps use DeckCraft").click();
    harness.run_steps(4);
    assert_eq!(*switched.lock().unwrap(), [true], "the switch was saved");
    assert!(harness.state().agents.as_ref().and_then(|a| a.status().port).is_some(), "the window listens for AI apps");
    harness.get_by_role_and_label(Role::Button, "Claude Desktop").click_accesskit();
    harness.run_steps(3);
    let copied = ClipboardHandle::of(&harness.ctx).read_text().unwrap().unwrap_or_default();
    assert!(copied.contains("deckcraft-cli"), "copied {copied:?}; status {:?}", harness.state().status);
    assert!(harness.query_by_label_contains("pupil names").is_some(), "the privacy notice shows");
    let _ = std::fs::remove_dir_all(&base);
}

/// Renders Preferences › AI Integrations (switched on, waiting for an app) to the PNG named by
/// `DC_AI_PAGE_PNG`, for a person to look at: `cargo test -p deckcraft-ui-egui ai_page_picture -- --ignored`.
#[test]
#[ignore = "writes a picture for a person to look at"]
fn ai_page_picture() {
    let Some(path) = std::env::var_os("DC_AI_PAGE_PNG") else { return };
    let base = folders("picture");
    let (mut harness, _) = window_with_own_switch(&base, true, Some(PathBuf::from("/Applications/DeckCraft.app/Contents/MacOS/deckcraft-cli")));
    harness.state_mut().open_dialog("preferences", json!({"page": super::PAGE}));
    harness.run_steps(4);
    // Searching (the search field has the focus) shows the page alone, as a person would find it.
    harness.event(egui::Event::Text("Claude".into()));
    harness.run_steps(6);
    harness.render().unwrap().save(path).unwrap();
    let _ = std::fs::remove_dir_all(&base);
}
