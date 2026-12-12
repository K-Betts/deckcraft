//! Media settings PowerPoint keeps in the timing tree, spliced into an exported deck and read back.

use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use deckcraft_geom::Xfrm;
use deckcraft_model::{MediaClip, ShapeId, ShapeKind, defaults};

fn node(tag: &str, attrs: &str, spid: u32, media: &str, ctn: &str) -> String {
    format!(
        r#"<p:par><p:cTn id="2" fill="hold"><p:childTnLst><p:{tag}{attrs}><p:cMediaNode{media}><p:cTn id="3"{ctn}/><p:tgtEl><p:spTgt spid="{spid}"/></p:tgtEl></p:cMediaNode></p:{tag}></p:childTnLst></p:cTn></p:par>"#
    )
}

fn clips(nodes: impl Fn(u32, u32) -> String) -> Vec<MediaClip> {
    let mut p = defaults::new_presentation(None);
    let video = p.add_media("clip.mp4", "video/mp4", b"video".to_vec()).expect("media");
    let audio = p.add_media("clip.m4a", "audio/mp4", b"audio".to_vec()).expect("media");
    let mut ids = vec![];
    for (media, is_video) in [(video, true), (audio, false)] {
        let id = ShapeId(p.alloc_id().expect("id"));
        ids.push(id.0);
        let s = deckcraft_model::Shape {
            id,
            name: "Clip".into(),
            xfrm: Some(Xfrm::new(40.0, 40.0, 200.0, 100.0)),
            kind: ShapeKind::Media(MediaClip { media, video: is_video, volume: 1.0, ..Default::default() }),
            ..Default::default()
        };
        Arc::make_mut(&mut p.slides[0]).shapes.push(s);
    }
    let timing = format!(
        r#"<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>{}</p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>"#,
        nodes(ids[0], ids[1])
    );
    let bytes = deckcraft_pptx::export(&p).expect("export");
    let mut z = zip::ZipArchive::new(Cursor::new(&bytes)).expect("zip");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("entry");
        let mut d = vec![];
        f.read_to_end(&mut d).expect("read");
        if f.name() == "ppt/slides/slide1.xml" {
            let s = String::from_utf8(d).expect("utf8");
            assert!(!s.contains("<p:timing"));
            let end = s.rfind("</p:sld>").expect("end");
            d = format!("{}{timing}{}", &s[..end], &s[end..]).into_bytes();
        }
        out.start_file(f.name(), zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&d).expect("write");
    }
    let q = deckcraft_pptx::import(&out.finish().expect("finish").into_inner()).expect("import");
    q.slides[0]
        .shapes
        .iter()
        .filter_map(|s| match &s.kind {
            ShapeKind::Media(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn video_settings_are_read_from_the_timing_tree() {
    let c = clips(|v, _| node("video", r#" fullScrn="1""#, v, r#" vol="80000" showWhenStopped="0""#, r#" repeatCount="indefinite""#));
    assert_eq!((c[0].volume, c[0].hide_while_not_playing, c[0].loop_play, c[0].full_screen), (0.8, true, true, true));
    // The sound next to it has no node: defaults stay.
    assert_eq!((c[1].volume, c[1].hide_while_not_playing, c[1].loop_play, c[1].full_screen), (1.0, false, false, false));
}

#[test]
fn muted_audio_has_no_volume_and_other_clips_keep_theirs() {
    let c = clips(|_, a| node("audio", "", a, r#" vol="50000" mute="1""#, ""));
    assert_eq!(c[0].volume, 1.0);
    assert_eq!((c[1].volume, c[1].loop_play, c[1].full_screen), (0.0, false, false));
}

/// One slide's XML from an exported deck.
fn slide_xml(bytes: &[u8]) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut s = String::new();
    z.by_name("ppt/slides/slide1.xml").expect("slide").read_to_string(&mut s).expect("read");
    s
}

/// The text from the first `open` to the matching `close` (both included), or "" when absent.
fn span<'a>(xml: &'a str, open: &str, close: &str) -> &'a str {
    let Some(a) = xml.find(open) else { return "" };
    let b = xml[a..].find(close).map_or(xml.len(), |b| a + b + close.len());
    &xml[a..b]
}

fn media_deck(clips: Vec<MediaClip>) -> deckcraft_model::Presentation {
    let mut p = defaults::new_presentation(None);
    for (i, mut clip) in clips.into_iter().enumerate() {
        let (name, ct) = if clip.video { ("clip.mp4", "video/mp4") } else { ("clip.m4a", "audio/mp4") };
        clip.media = p.add_media(name, ct, format!("media{i}").into_bytes()).expect("media");
        let id = ShapeId(p.alloc_id().expect("id"));
        let s = deckcraft_model::Shape {
            id,
            name: format!("Clip {i}"),
            xfrm: Some(Xfrm::new(40.0 + 220.0 * i as f64, 40.0, 200.0, 100.0)),
            kind: ShapeKind::Media(clip),
            ..Default::default()
        };
        Arc::make_mut(&mut p.slides[0]).shapes.push(s);
    }
    p
}

fn media_of(p: &deckcraft_model::Presentation) -> Vec<MediaClip> {
    p.slides[0]
        .shapes
        .iter()
        .filter_map(|s| match &s.kind {
            ShapeKind::Media(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

/// Every playback option on the Playback tab survives save → open → save, and the second save
/// writes the same timing and `p14:media` XML as the first (issue #74).
#[test]
fn playback_options_round_trip_with_identical_xml() {
    let video = MediaClip {
        video: true,
        volume: 0.6,
        autoplay: true,
        full_screen: true,
        hide_while_not_playing: true,
        loop_play: true,
        rewind: true,
        trim_start_ms: 1_500,
        trim_end_ms: 9_250,
        fade_in_ms: 500,
        fade_out_ms: 750,
        ..Default::default()
    };
    // On-click audio that plays across slides, muted.
    let audio = MediaClip { video: false, volume: 0.0, play_across_slides: true, fade_in_ms: 250, ..Default::default() };
    let p = media_deck(vec![video.clone(), audio.clone()]);
    let first = deckcraft_pptx::export(&p).expect("export");
    let x1 = slide_xml(&first);

    let timing = span(&x1, "<p:timing>", "</p:timing>");
    assert!(!timing.is_empty(), "{}", &x1[x1.len().saturating_sub(1500)..]);
    let video_node = span(timing, "<p:video", "</p:video>");
    assert!(video_node.contains(r#"fullScrn="1""#), "{video_node}");
    assert!(video_node.contains(r#"vol="60000""#) && video_node.contains(r#"showWhenStopped="0""#), "{video_node}");
    assert!(video_node.contains(r#"repeatCount="indefinite""#) && video_node.contains(r#"fill="remove""#), "{video_node}");
    assert!(video_node.contains(r#"<p:cond delay="0"/>"#), "autoplay: {video_node}");
    let audio_node = span(timing, "<p:audio", "</p:audio>");
    assert!(audio_node.contains(r#"vol="0""#) && audio_node.contains(r#"mute="1""#) && audio_node.contains(r#"numSld="999""#), "{audio_node}");
    assert!(audio_node.contains(r#"<p:cond delay="indefinite"/>"#) && audio_node.contains(r#"fill="hold""#), "{audio_node}");
    assert!(!audio_node.contains("fullScrn") && !audio_node.contains("repeatCount"), "{audio_node}");
    assert!(x1.contains(r#"<p14:trim st="1500" end="9250"/>"#), "trim");
    assert!(x1.contains(r#"<p14:fade in="500" out="750"/>"#) && x1.contains(r#"<p14:fade in="250"/>"#), "fades");

    let q = deckcraft_pptx::import(&first).expect("import");
    let c = media_of(&q);
    assert_eq!(c.len(), 2);
    for (got, want) in c.iter().zip([&video, &audio]) {
        let pick = |m: &MediaClip| {
            (
                m.video,
                (m.volume * 100.0).round() as i64,
                m.autoplay,
                m.full_screen,
                m.hide_while_not_playing,
                m.loop_play,
                m.rewind,
                m.play_across_slides,
                (m.trim_start_ms, m.trim_end_ms, m.fade_in_ms, m.fade_out_ms),
            )
        };
        assert_eq!(pick(got), pick(want));
    }

    let x2 = slide_xml(&deckcraft_pptx::export(&q).expect("export again"));
    assert_eq!(span(&x2, "<p:timing>", "</p:timing>"), timing);
    for tag in ["<p14:trim", "<p14:fade"] {
        let all = |x: &str| x.match_indices(tag).map(|(i, _)| span(&x[i..], tag, "/>").to_string()).collect::<Vec<_>>();
        assert_eq!(all(&x2), all(&x1), "{tag}");
    }
}

#[test]
fn clips_with_default_playback_write_no_timing() {
    let p = media_deck(vec![MediaClip { video: true, volume: 1.0, ..Default::default() }]);
    let x = slide_xml(&deckcraft_pptx::export(&p).expect("export"));
    assert!(!x.contains("<p:timing"), "{}", span(&x, "<p:timing>", "</p:timing>"));
}

#[test]
fn a_media_node_inside_a_click_step_is_not_start_automatically() {
    // Inside a click group (the par's own start waits for a click) a zero delay doesn't make the
    // clip start with the slide.
    let c = clips(|v, _| {
        node("video", "", v, "", r#" fill="remove""#)
            .replacen(r#"<p:cTn id="2" fill="hold">"#, r#"<p:cTn id="2" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst>"#, 1)
            .replace(r#"<p:cTn id="3" fill="remove"/>"#, r#"<p:cTn id="3" fill="remove"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>"#)
    });
    assert!(!c[0].autoplay);
    assert!(c[0].rewind);
}
