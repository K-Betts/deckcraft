//! Bakes the Y11 revision hub's questions into a private build (see `src/maths/hub.rs`).
//!
//! `DECKCRAFT_HUB_BANK` names the folder `tools/hub-import/hub_import.py` wrote (by default
//! `~/Library/Application Support/DeckCraft/hub`). Unset (every public build and CI), the app is
//! built with none. Set, the folder must hold the importer's `manifest.json` (with its format
//! mark, so `packaging/web/check-public.sh` can find the questions in a build) and the build fails
//! otherwise, rather than quietly making a copy without them. Only counts are printed.
//!
//! `OUT_DIR/hub_baked.rs` gets the three files' text and the exam pictures, packed into one file
//! (`hub_pictures.bin`) with a sorted index of `(name, start, length)`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The importer's format mark, in two pieces so that this file never holds it whole.
const MARK: [&str; 2] = ["deckcraft-hub-bank", "/1"];

pub fn bake(out: &Path) {
    println!("cargo:rerun-if-env-changed=DECKCRAFT_HUB_BANK");
    let text = match std::env::var("DECKCRAFT_HUB_BANK").ok().filter(|v| !v.trim().is_empty()) {
        Some(dir) => baked(&PathBuf::from(dir), out),
        None => none(),
    };
    if let Err(e) = std::fs::write(out.join("hub_baked.rs"), text) {
        fail(&format!("cannot write hub_baked.rs: {e}"));
    }
}

fn none() -> String {
    "pub const QUESTIONS: Option<&str> = None;\npub const MANIFEST: Option<&str> = None;\npub const EXAM: Option<&str> = None;\n\
     static BLOB: &[u8] = &[];\nstatic INDEX: &[(&str, usize, usize)] = &[];\n"
        .to_string()
}

fn fail(msg: &str) -> ! {
    eprintln!("DECKCRAFT_HUB_BANK: {msg}");
    std::process::exit(1);
}

fn baked(dir: &Path, out: &Path) -> String {
    println!("cargo:rerun-if-changed={}", dir.display());
    let manifest = dir.join("manifest.json");
    match std::fs::read_to_string(&manifest) {
        Ok(m) if m.contains(&MARK.concat()) => {}
        Ok(_) => fail(&format!("{} is not the revision hub importer's manifest", manifest.display())),
        Err(e) => fail(&format!("no {} ({e}); run python3 tools/hub-import/hub_import.py --out {} first", manifest.display(), dir.display())),
    }
    let file = |p: PathBuf| -> String { if p.is_file() { format!("Some(include_str!({:?}))", p.display().to_string()) } else { "None".to_string() } };
    let crops = dir.join("exam").join("derived").join("exam_crops");
    let mut names: Vec<(String, PathBuf)> = std::fs::read_dir(&crops)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")))
        .filter_map(|p| Some((p.file_name()?.to_str()?.to_string(), p)))
        .collect();
    names.sort();
    let mut blob = Vec::new();
    let mut index = String::from("static INDEX: &[(&str, usize, usize)] = &[\n");
    for (name, path) in &names {
        let bytes = std::fs::read(path).unwrap_or_else(|e| fail(&format!("cannot read a picture ({e})")));
        let _ = writeln!(index, "    ({name:?}, {}, {}),", blob.len(), bytes.len());
        blob.extend_from_slice(&bytes);
    }
    index.push_str("];\n");
    let bin = out.join("hub_pictures.bin");
    if let Err(e) = std::fs::write(&bin, &blob) {
        fail(&format!("cannot write the pictures ({e})"));
    }
    println!(
        "cargo:warning=baking in the Y11 revision hub's questions ({} exam pictures, {} MB): this build is private; never publish it",
        names.len(),
        blob.len() >> 20
    );
    format!(
        "pub const QUESTIONS: Option<&str> = {};\npub const MANIFEST: Option<&str> = {};\npub const EXAM: Option<&str> = {};\n\
         static BLOB: &[u8] = include_bytes!({:?});\n{index}",
        file(dir.join("questions.json")),
        file(manifest.clone()),
        file(dir.join("exam").join("items").join("exam").join("hub.json")),
        bin.display().to_string(),
    )
}
