//! A sound clip without a poster keeps its speaker icon through a .pptx save and reopen: the file
//! carries a speaker icon as the clip's picture (as PowerPoint stores an audio object), and on
//! reopening the clip has no poster again, so DeckCraft draws its own speaker glyph.

use std::io::{Cursor, Read};
use std::sync::Arc;

use deckcraft_geom::Xfrm;
use deckcraft_model::{MediaClip, MediaId, Presentation, ShapeId, ShapeKind, defaults};

/// A deck with a sound clip and a video clip, neither with a poster, plus a sound with `poster`.
fn deck(poster: Option<Vec<u8>>) -> Presentation {
    let mut p = defaults::new_presentation(None);
    let video = p.add_media("clip.mp4", "video/mp4", b"video".to_vec()).expect("media");
    let audio = p.add_media("clip.m4a", "audio/mp4", b"audio".to_vec()).expect("media");
    let poster = poster.map(|png| p.add_media("cover.png", "image/png", png).expect("media"));
    let mut clips = vec![(video, true, None), (audio, false, None)];
    if poster.is_some() {
        clips.push((audio, false, poster));
    }
    for (media, video, poster) in clips {
        let id = ShapeId(p.alloc_id().expect("id"));
        let s = deckcraft_model::Shape {
            id,
            name: "Clip".into(),
            xfrm: Some(Xfrm::new(40.0, 40.0, 48.0, 48.0)),
            kind: ShapeKind::Media(MediaClip { media, video, poster, volume: 1.0, ..Default::default() }),
            ..Default::default()
        };
        Arc::make_mut(&mut p.slides[0]).shapes.push(s);
    }
    p
}

fn clips(p: &Presentation) -> Vec<MediaClip> {
    p.slides[0]
        .shapes
        .iter()
        .filter_map(|s| match &s.kind {
            ShapeKind::Media(m) => Some(m.clone()),
            _ => None,
        })
        .collect()
}

fn part(bytes: &[u8], name: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).expect("zip");
    let mut f = z.by_name(name).expect(name);
    let mut d = vec![];
    f.read_to_end(&mut d).expect("read");
    d
}

/// The image part the `n`th `p:blipFill` on slide 1 points at.
fn blip_part(bytes: &[u8], n: usize) -> Vec<u8> {
    let slide = String::from_utf8(part(bytes, "ppt/slides/slide1.xml")).expect("utf8");
    let fill = slide.split("<p:blipFill").nth(n + 1).expect("blipFill");
    let rid = fill.split("r:embed=\"").nth(1).and_then(|r| r.split('"').next()).expect("r:embed");
    let rels = String::from_utf8(part(bytes, "ppt/slides/_rels/slide1.xml.rels")).expect("utf8");
    let rel = rels.split("<Relationship ").find(|r| r.contains(&format!("Id=\"{rid}\""))).expect("rel");
    let target = rel.split("Target=\"").nth(1).and_then(|t| t.split('"').next()).expect("target");
    part(bytes, &format!("ppt/{}", target.trim_start_matches("../")))
}

#[test]
fn sound_without_poster_saves_a_speaker_icon_and_reopens_without_a_poster() {
    let bytes = deckcraft_pptx::export(&deck(None)).expect("export");
    // The sound's picture is a visible speaker icon, not a 1×1 transparent stand-in.
    let icon = image::load_from_memory(&blip_part(&bytes, 1)).expect("png").to_rgba8();
    assert_eq!(icon.dimensions(), (96, 96));
    assert!(icon.pixels().filter(|p| p[3] > 200).count() > 500, "the icon is drawn, not blank");
    let q = deckcraft_pptx::import(&bytes).expect("import");
    let c = clips(&q);
    assert_eq!(c.len(), 2);
    assert!(!c[1].video);
    assert_eq!(c[1].poster, None, "the speaker icon is not taken for a poster");
    assert_eq!(c[0].poster, None, "nor is the video's blank stand-in picture");
    // Saving the reopened deck writes the icon again, and it still reopens without a poster.
    let again = deckcraft_pptx::export(&q).expect("export");
    assert_eq!(blip_part(&again, 1), blip_part(&bytes, 1));
    assert_eq!(clips(&deckcraft_pptx::import(&again).expect("import"))[1].poster, None);
}

#[test]
fn sound_with_its_own_poster_keeps_it() {
    let mut png = vec![];
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 30, 30, 255])).write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).expect("png");
    let q = deckcraft_pptx::import(&deckcraft_pptx::export(&deck(Some(png.clone()))).expect("export")).expect("import");
    let c = clips(&q);
    let poster: MediaId = c[2].poster.expect("poster kept");
    assert_eq!(q.media.iter().find(|m| m.id == poster).map(|m| m.data.as_slice()), Some(png.as_slice()));
    assert_eq!(c[1].poster, None);
}
