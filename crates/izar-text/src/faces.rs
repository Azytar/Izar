use std::fs;
use std::path::{Path, PathBuf};

use swash::FontRef;

use super::{FaceData, FaceSource, Font, normalize_name, search_font_dir};

pub(super) fn load_at(path: &Path, index: usize) -> Result<FaceData, String> {
    let bytes =
        fs::read(path).map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    FontRef::from_index(&bytes, index)
        .ok_or_else(|| format!("invalid font: {}", path.display()))?;
    Ok(FaceData { bytes, index })
}

pub(super) fn style_source(family: &str, style: &str) -> Option<FaceSource> {
    let family = family.trim();
    // An explicit file must exist. Never let Fontconfig turn a missing
    // path into the nearest installed face with the requested style.
    if family.is_empty() || family.contains('/') || Path::new(family).is_file() {
        return Font::resolve_family_face(family);
    }
    if let Some((path, index)) = Font::resolve_family_face(family)
        && style_attributes_match(&path, index, style)
    {
        return Some((path, index));
    }
    // A full face name such as "Liberation Mono Bold" can otherwise
    // resolve to an unrelated substitute when treated as a family.
    let family = family
        .strip_suffix(style)
        .and_then(|base| base.strip_suffix(' '))
        .filter(|base| !base.is_empty())
        .unwrap_or(family);
    for candidate in [
        style.to_owned(),
        style
            .replace("Italic", "Oblique")
            .replace("italic", "oblique"),
    ] {
        // Fontconfig accepts a separate style. A match can still be Regular
        // when only the Oblique spelling is available, so verify the face.
        if let Some((path, index)) = super::fc_find_family(family, Some(&candidate))
            && style_attributes_match(&path, index, style)
        {
            return Some((path, index));
        }
        if let Some((path, 0)) = Font::resolve_family_face(&format!("{family} {candidate}"))
            && named_style_matches(&path, family, &candidate)
        {
            return Some((path, 0));
        }
    }
    None
}

pub(super) fn sibling_style_path(path: &Path, style: &str) -> Option<PathBuf> {
    let family = family_stem(path);
    let parent = path.parent().unwrap_or(Path::new("."));
    for style in [
        style.to_owned(),
        style
            .replace("Italic", "Oblique")
            .replace("italic", "oblique"),
    ] {
        if let Some(path) = search_font_dir(parent, &format!("{family}{style}"))
            && named_style_matches(&path, &family, &style)
        {
            return Some(path);
        }
    }
    None
}

fn named_style_matches(path: &Path, family: &str, style: &str) -> bool {
    let stem = normalize_name(
        &path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase(),
    );
    let query = normalize_name(&format!("{family}{style}").to_lowercase());
    // General family search permits a shorter family prefix. A style query
    // must not accept Regular before trying the Italic/Oblique alias.
    if !stem.contains(&query) {
        return false;
    }
    if matches!(
        normalize_name(&style.to_lowercase()).as_str(),
        "regular" | "bold" | "italic" | "oblique" | "bolditalic" | "boldoblique"
    ) {
        style_attributes_match(path, 0, style)
    } else {
        true
    }
}

fn style_attributes_match(path: &Path, index: usize, style: &str) -> bool {
    let expected = match normalize_name(&style.to_lowercase()).as_str() {
        "regular" => (false, false),
        "bold" => (true, false),
        "italic" | "oblique" => (false, true),
        "bolditalic" | "boldoblique" => (true, true),
        _ => return false,
    };
    let Ok(face) = load_at(path, index) else {
        return false;
    };
    let attributes = FontRef::from_index(&face.bytes, face.index)
        .unwrap()
        .attributes();
    (
        attributes.weight().0 >= 600,
        attributes.style() != swash::Style::Normal,
    ) == expected
}

pub(super) fn load_styles(path: &Path) -> [Option<FaceData>; 3] {
    let family = family_stem(path);
    let parent = path.parent().unwrap_or(Path::new("."));
    std::array::from_fn(|slot| {
        let names: &[&str] = match slot {
            0 => &["Bold"],
            1 => &["Italic", "Oblique"],
            _ => &["BoldItalic", "BoldOblique"],
        };
        names.iter().find_map(|style| {
            let path = search_font_dir(parent, &format!("{family}{style}"))?;
            let face = load_at(&path, 0).ok()?;
            let attributes = FontRef::from_index(&face.bytes, face.index)?.attributes();
            let bold = attributes.weight().0 >= 600;
            let italic = attributes.style() != swash::Style::Normal;
            (bold == (slot != 1) && italic == (slot != 0)).then_some(face)
        })
    })
}

pub(super) fn family_stem(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    for suffix in [
        "BoldItalic",
        "BoldOblique",
        "Regular",
        "Bold",
        "Italic",
        "Oblique",
    ] {
        if stem.to_lowercase().ends_with(&suffix.to_lowercase()) {
            return stem[..stem.len() - suffix.len()]
                .trim_end_matches(['-', '_'])
                .to_owned();
        }
    }
    stem.into_owned()
}

pub(super) fn covers(face: FontRef<'_>, text: &str) -> bool {
    text.chars().all(|ch| {
        // These controls affect shaping but deliberately have no glyph of
        // their own. Requiring them in cmap rejects valid emoji ligatures.
        matches!(ch, '\u{200c}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}'
            | '\u{e0020}'..='\u{e007f}' | '\u{e0100}'..='\u{e01ef}')
            || face.charmap().map(ch) != 0
    })
}

pub(super) fn has_color(face: FontRef<'_>) -> bool {
    face.color_strikes().next().is_some() || face.color_palettes().next().is_some()
}
