//! Brand profiles and branded designs for Beholding Christ PDF Studio.
//!
//! A [`Profile`] is a named set of colours, fonts, a logo and footer text. Two ship built in
//! (Beholding Christ and TCGF); the user's own profiles, and edited copies of the built-in ones,
//! are JSON files in the brands folder ([`brands_dir`]). A file whose id matches a built-in
//! profile replaces it.
//!
//! Designs (reports, infographics, cover pages) arrive as SVG. [`apply_tokens`] fills in
//! `{{brand.*}}` placeholders from a profile, and [`svg_to_pdf`] turns each design into a
//! one-page PDF the automation layer inserts or saves.

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value, json};
use svg2pdf::usvg;

/// The folder user profiles live in: `BCPDF_BRANDS_DIR` when set, otherwise
/// `<config dir>/Beholding Christ PDF Studio/Brands` (`%APPDATA%` on Windows).
#[must_use]
pub fn brands_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("BCPDF_BRANDS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    dirs::config_dir().map(|d| d.join("Beholding Christ PDF Studio").join("Brands"))
}

/// What went wrong with a profile or a design.
#[derive(Debug)]
pub enum BrandError {
    /// No profile has this id.
    Unknown(String),
    /// The arguments or file contents are not a usable profile or design.
    Invalid(String),
    /// Reading or writing the brands folder failed.
    Io(String),
}

impl std::fmt::Display for BrandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(id) => write!(f, "no brand profile named {id:?} (see brand_list)"),
            Self::Invalid(m) | Self::Io(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for BrandError {}

/// The colour slots every profile has, in the order tools list them.
pub const COLOR_SLOTS: [&str; 7] = ["primary", "secondary", "accent", "neutral", "light", "text", "background"];

/// A brand profile, kept as JSON so new fields round-trip without a schema change.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile(pub Map<String, Value>);

impl Profile {
    /// The profile's id (its file name, without `.json`).
    #[must_use]
    pub fn id(&self) -> &str {
        self.0.get("id").and_then(Value::as_str).unwrap_or("")
    }

    fn str_at(&self, group: &str, key: &str) -> Option<&str> {
        self.0.get(group).and_then(|g| g.get(key)).and_then(Value::as_str)
    }

    /// The value a `{{brand.<token>}}` placeholder takes, if the profile has one.
    #[must_use]
    pub fn token(&self, token: &str) -> Option<String> {
        match token {
            "name" | "footer" | "tagline" | "website" => self.0.get(token).and_then(Value::as_str).map(str::to_owned),
            "heading_font" => self.str_at("fonts", "heading").map(str::to_owned),
            "body_font" => self.str_at("fonts", "body").map(str::to_owned),
            // Logos, each falling back to its nearest sibling: the dark versions to the light ones,
            // the wide versions to the square ones.
            "logo" => self.logo("logo_svg", LOGO_BOX),
            "logo_dark" => self.logo("logo_dark_svg", LOGO_BOX).or_else(|| self.token("logo")),
            "logo_wide" => self.logo("logo_wide_svg", WIDE_BOX).or_else(|| self.logo("logo_svg", WIDE_BOX)),
            "logo_wide_dark" => {
                self.logo("logo_wide_dark_svg", WIDE_BOX).or_else(|| self.logo("logo_dark_svg", WIDE_BOX)).or_else(|| self.token("logo_wide"))
            }
            t => match t.strip_prefix("palette.") {
                Some(name) => self.str_at("palette", name).map(str::to_owned),
                None => self.str_at("colors", t).map(str::to_owned),
            },
        }
    }

    fn logo(&self, key: &str, (w, h): (u32, u32)) -> Option<String> {
        self.0.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(|svg| fit_logo(svg, w, h))
    }

    /// A summary for listings: id, name, colours, fonts and whether a logo is set.
    #[must_use]
    pub fn summary(&self) -> Value {
        let logos: Vec<&str> = ["logo_svg", "logo_dark_svg", "logo_wide_svg", "logo_wide_dark_svg"]
            .iter()
            .filter(|k| self.0.get(**k).and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()))
            .map(|k| k.trim_end_matches("_svg"))
            .collect();
        json!({
            "id": self.id(),
            "name": self.0.get("name"),
            "colors": self.0.get("colors"),
            "fonts": self.0.get("fonts"),
            "has_logo": self.0.get("logo_svg").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty()),
            "logos": logos,
        })
    }
}

/// The canvas `{{brand.logo}}` and `{{brand.logo_dark}}` draw on.
pub const LOGO_BOX: (u32, u32) = (256, 256);
/// The canvas the wide (horizontal) logos draw on.
pub const WIDE_BOX: (u32, u32) = (1024, 256);

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let len = tag[at..].find('"')?;
    Some(&tag[at..at + len])
}

/// A logo as a nested `<svg>` that fills a `w`×`h` canvas at the origin, centred and scaled to
/// fit without distortion. Markup without an outer `<svg>` is wrapped as it is.
fn fit_logo(svg: &str, w: u32, h: u32) -> String {
    let wrap = |view_box: &str, body: &str| {
        format!(
            r#"<svg x="0" y="0" width="{w}" height="{h}" viewBox="{view_box}" preserveAspectRatio="xMidYMid meet" overflow="visible">{body}</svg>"#
        )
    };
    let Some(open) = svg.find("<svg") else { return wrap(&format!("0 0 {w} {h}"), svg) };
    let Some(body_start) = svg[open..].find('>').map(|i| open + i + 1) else { return wrap(&format!("0 0 {w} {h}"), svg) };
    let tag = &svg[open..body_start];
    let body_end = svg.rfind("</svg>").filter(|&e| e >= body_start).unwrap_or(svg.len());
    let view_box = attr(tag, "viewBox").map(str::to_owned).or_else(|| {
        let num = |n: &str| attr(tag, n).and_then(|v| v.trim_end_matches("px").parse::<f64>().ok());
        Some(format!("0 0 {} {}", num("width")?, num("height")?))
    });
    wrap(view_box.as_deref().unwrap_or(&format!("0 0 {w} {h}")), &svg[body_start..body_end])
}

/// The Beholding Christ emblem on a 256×256 canvas, traced from the master mark: a split circle
/// (navy left, light teal right) in a teal ring, with five rays fanning off the light side.
const BC_EMBLEM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><g transform="scale(0.117431) translate(-561 -330)"><path d="M1420 620 A800 800 0 0 0 1420 2220 Z" fill="#002e53"/><path d="M1420 620 A800 800 0 0 1 1420 2220 Z" fill="#3ab5b0" fill-opacity="0.13"/><line x1="620" y1="1420" x2="1420" y2="1420" stroke="#3ab5b0" stroke-width="18" stroke-opacity="0.3"/><line x1="1420" y1="1420" x2="2276.5" y2="468.8" stroke="#3ab5b0" stroke-width="22" stroke-linecap="round" stroke-opacity="0.3"/><line x1="1420" y1="1420" x2="2276.5" y2="2371.2" stroke="#3ab5b0" stroke-width="22" stroke-linecap="round" stroke-opacity="0.3"/><line x1="1420" y1="1420" x2="2589.3" y2="899.4" stroke="#3ab5b0" stroke-width="30" stroke-linecap="round" stroke-opacity="0.45"/><line x1="1420" y1="1420" x2="2589.3" y2="1940.6" stroke="#3ab5b0" stroke-width="30" stroke-linecap="round" stroke-opacity="0.45"/><line x1="1420" y1="1420" x2="2700.0" y2="1420.0" stroke="#3ab5b0" stroke-width="38" stroke-linecap="round" stroke-opacity="0.78"/><line x1="1420" y1="620" x2="1420" y2="2220" stroke="#3ab5b0" stroke-width="28" stroke-opacity="0.8"/><circle cx="1420" cy="1420" r="800" fill="none" stroke="#3ab5b0" stroke-width="42"/><circle cx="1420" cy="1420" r="56" fill="#3ab5b0" fill-opacity="0.95"/></g></svg>"##;

/// The TCGF logos (stacked and horizontal, for light and dark backgrounds), traced from the
/// church's master artwork.
const TCGF_LOGO: &str = include_str!("../logos/tcgf-stacked.svg");
const TCGF_LOGO_DARK: &str = include_str!("../logos/tcgf-stacked-dark.svg");
const TCGF_LOGO_WIDE: &str = include_str!("../logos/tcgf-wide.svg");
const TCGF_LOGO_WIDE_DARK: &str = include_str!("../logos/tcgf-wide-dark.svg");

/// The profiles that ship with the app.
#[must_use]
pub fn builtin() -> Vec<Profile> {
    let bc = json!({
        "id": "beholding-christ",
        "name": "Beholding Christ",
        "colors": {"primary": "#002e53", "secondary": "#3ab5b0", "accent": "#3ab5b0", "neutral": "#505151", "light": "#e9f5f4", "text": "#002e53", "background": "#ffffff"},
        "palette": {"navy": "#002e53", "teal": "#3ab5b0", "steel": "#505151", "white": "#ffffff"},
        "fonts": {"heading": "Georgia, serif", "body": "Georgia, serif"},
        "footer": "Beholding Christ",
        "website": "beholdingchrist.substack.com",
        "logo_svg": BC_EMBLEM,
        "logo_dark_svg": BC_EMBLEM.replace(r##"fill="#3ab5b0" fill-opacity="0.13""##, r##"fill="#3ab5b0" fill-opacity="0.18""##).replace(r##"fill="#002e53"/>"##, r##"fill="#002e53" fill-opacity="0.25"/>"##),
    });
    let tcgf = json!({
        "id": "tcgf",
        "name": "Twin Cities Grace Fellowship",
        "colors": {"primary": "#002e53", "secondary": "#003c4c", "accent": "#fec558", "neutral": "#6f818a", "light": "#ebe8e5", "text": "#002e53", "background": "#ffffff"},
        "palette": {"navy": "#002e53", "deep_teal": "#003c4c", "warm_gray": "#ebe8e5", "sage": "#aac27e", "seafoam": "#80c0c9", "slate": "#6f818a", "gold": "#fec558", "coral": "#f48474"},
        "fonts": {"heading": "Figtree, Segoe UI, Arial, sans-serif", "body": "Figtree, Segoe UI, Arial, sans-serif"},
        "footer": "Twin Cities Grace Fellowship",
        "website": "twincitiesgracefellowship.com",
        "logo_svg": TCGF_LOGO,
        "logo_dark_svg": TCGF_LOGO_DARK,
        "logo_wide_svg": TCGF_LOGO_WIDE,
        "logo_wide_dark_svg": TCGF_LOGO_WIDE_DARK,
    });
    [bc, tcgf].into_iter().filter_map(|v| v.as_object().cloned()).map(Profile).collect()
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// A brands folder: [`Store::default`] is the user's ([`brands_dir`]).
#[derive(Clone, Debug)]
pub struct Store {
    dir: Option<PathBuf>,
}

impl Default for Store {
    fn default() -> Self {
        Self { dir: brands_dir() }
    }
}

impl Store {
    /// A store over this folder.
    #[must_use]
    pub fn at(dir: PathBuf) -> Self {
        Self { dir: Some(dir) }
    }

    fn read_dir_profiles(&self) -> Vec<Profile> {
        let Some(dir) = self.dir.as_ref() else { return vec![] };
        let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
        let mut out = vec![];
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) else { continue };
            let profile = Profile(map);
            if valid_id(profile.id()) {
                out.push(profile);
            }
        }
        out
    }

    /// Every profile: the built-in ones (replaced by a saved file with the same id), then the
    /// user's own, sorted by id.
    #[must_use]
    pub fn list(&self) -> Vec<Profile> {
        let saved = self.read_dir_profiles();
        let mut all: Vec<Profile> = builtin().into_iter().filter(|b| !saved.iter().any(|s| s.id() == b.id())).collect();
        let mut own = saved;
        own.sort_by(|a, b| a.id().cmp(b.id()));
        all.extend(own);
        all
    }

    /// The profile with this id.
    ///
    /// # Errors
    /// [`BrandError::Unknown`] when there is none.
    pub fn get(&self, id: &str) -> Result<Profile, BrandError> {
        self.list().into_iter().find(|p| p.id() == id).ok_or_else(|| BrandError::Unknown(id.to_owned()))
    }

    /// Create or update a profile. `changes` holds the fields to set (`name`, `colors`, `palette`,
    /// `fonts`, `footer`, `website`, `tagline`, `logo_svg`); objects merge key by key into the
    /// profile named by `based_on` (or the existing one with this id), so a variant for one product
    /// needs only what differs.
    ///
    /// # Errors
    /// An invalid id or colour, an unknown `based_on`, or a failed write.
    pub fn save(&self, id: &str, based_on: Option<&str>, changes: &Map<String, Value>) -> Result<Profile, BrandError> {
        if !valid_id(id) {
            return Err(BrandError::Invalid("id must be 1–64 lowercase letters, digits or hyphens, like \"romans-study-guide\"".into()));
        }
        let mut map = match based_on {
            Some(base) => self.get(base)?.0,
            None => self.get(id).map(|p| p.0).unwrap_or_default(),
        };
        for (key, value) in changes {
            match (key.as_str(), value) {
                ("colors" | "palette" | "fonts", Value::Object(add)) => {
                    for (slot, v) in add {
                        let Some(s) = v.as_str() else {
                            return Err(BrandError::Invalid(format!("{key}.{slot} must be a string")));
                        };
                        if key != "fonts" && !is_hex_color(s) {
                            return Err(BrandError::Invalid(format!("{key}.{slot} must be a #RRGGBB colour, not {s:?}")));
                        }
                    }
                    let entry = map.entry(key.clone()).or_insert_with(|| json!({}));
                    if let Value::Object(existing) = entry {
                        existing.extend(add.clone());
                    } else {
                        *entry = Value::Object(add.clone());
                    }
                }
                (
                    "name" | "footer" | "website" | "tagline" | "logo_svg" | "logo_dark_svg" | "logo_wide_svg" | "logo_wide_dark_svg",
                    Value::String(_) | Value::Null,
                ) => {
                    map.insert(key.clone(), value.clone());
                }
                _ => return Err(BrandError::Invalid(format!("{key} can't be set to {value}"))),
            }
        }
        map.insert("id".into(), json!(id));
        map.entry("name").or_insert_with(|| json!(id));
        let dir = self.dir.as_ref().ok_or_else(|| BrandError::Io("no folder to keep brand profiles in".into()))?;
        std::fs::create_dir_all(dir).map_err(|e| BrandError::Io(format!("{}: {e}", dir.display())))?;
        let text = serde_json::to_string_pretty(&Value::Object(map.clone())).map_err(|e| BrandError::Io(e.to_string()))?;
        let path = dir.join(format!("{id}.json"));
        std::fs::write(&path, text).map_err(|e| BrandError::Io(format!("{}: {e}", path.display())))?;
        Ok(Profile(map))
    }

    /// Remove a saved profile. A built-in one goes back to its original values.
    ///
    /// # Errors
    /// [`BrandError::Unknown`] when no saved file has this id; a failed delete.
    pub fn delete(&self, id: &str) -> Result<(), BrandError> {
        if !valid_id(id) {
            return Err(BrandError::Unknown(id.to_owned()));
        }
        let path = self.dir.as_ref().ok_or_else(|| BrandError::Unknown(id.to_owned()))?.join(format!("{id}.json"));
        if !path.is_file() {
            return Err(BrandError::Unknown(id.to_owned()));
        }
        std::fs::remove_file(&path).map_err(|e| BrandError::Io(format!("{}: {e}", path.display())))
    }
}

fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// Replace each `{{brand.<token>}}` in `svg` with the profile's value. Returns the filled SVG and
/// the placeholders the profile has no value for (left in place, so the caller can report them).
#[must_use]
pub fn apply_tokens(svg: &str, profile: &Profile) -> (String, Vec<String>) {
    let mut out = String::with_capacity(svg.len());
    let mut missing = vec![];
    let mut rest = svg;
    while let Some(start) = rest.find("{{brand.") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 8..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let token = after[..end].trim();
        match profile.token(token) {
            Some(value) if token.starts_with("logo") => out.push_str(&value),
            Some(value) => out.push_str(&xml_escape(&value)),
            None => {
                if !missing.iter().any(|m| m == token) {
                    missing.push(token.to_owned());
                }
                out.push_str(&rest[start..start + 8 + end + 2]);
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    (out, missing)
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The largest SVG accepted, in bytes.
pub const MAX_SVG_BYTES: usize = 8 * 1024 * 1024;

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
    .clone()
}

/// One SVG design → a one-page PDF. One SVG unit is one point (Letter is 612×792, a 16:9 slide
/// 960×540). Only `data:` images are read; links to files or the web are ignored, so a design
/// can't pull in anything from the computer.
///
/// # Errors
/// [`BrandError::Invalid`] for SVG that is too large, can't be parsed or has no size.
pub fn svg_to_pdf(svg: &str) -> Result<Vec<u8>, BrandError> {
    svg_to_pdf_checked(svg).map(|(pdf, _)| pdf)
}

fn count_text(group: &usvg::Group) -> usize {
    group
        .children()
        .iter()
        .map(|node| match node {
            usvg::Node::Text(_) => 1,
            usvg::Node::Group(g) => count_text(g),
            _ => 0,
        })
        .sum()
}

/// [`svg_to_pdf`], plus how many `<text>` elements could not be drawn because no installed font
/// matched (they are left out of the page, so the caller must say so).
///
/// # Errors
/// As [`svg_to_pdf`].
pub fn svg_to_pdf_checked(svg: &str) -> Result<(Vec<u8>, usize), BrandError> {
    if svg.len() > MAX_SVG_BYTES {
        return Err(BrandError::Invalid(format!("the SVG is larger than {} MB", MAX_SVG_BYTES / 1024 / 1024)));
    }
    let options = usvg::Options {
        resources_dir: None,
        font_family: "serif".into(),
        fontdb: fonts(),
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(svg, &options).map_err(|e| BrandError::Invalid(format!("the SVG can't be read: {e}")))?;
    let size = tree.size();
    if size.width() < 36.0 || size.height() < 36.0 || size.width() > 14_400.0 || size.height() > 14_400.0 {
        return Err(BrandError::Invalid("the SVG's width and height must each be between 36 and 14400 points".into()));
    }
    let written = svg.matches("<text").count();
    let drawn = count_text(tree.root());
    let pdf = svg2pdf::to_pdf(&tree, svg2pdf::ConversionOptions::default(), svg2pdf::PageOptions::default())
        .map_err(|e| BrandError::Invalid(format!("the SVG can't be converted: {e}")))?;
    Ok((pdf, written.saturating_sub(drawn)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_fill_from_the_profile_and_unknown_ones_are_reported() {
        let bc = Store::default().get("beholding-christ").unwrap();
        let (svg, missing) = apply_tokens(r#"<rect fill="{{brand.primary}}"/><g>{{brand.logo}}</g>{{brand.nope}}"#, &bc);
        assert!(svg.contains("#002e53") && svg.contains("<circle"));
        assert!(svg.contains(r#"width="256" height="256""#), "the logo fills the 256×256 logo canvas");
        let tcgf = Store::default().get("tcgf").unwrap();
        let (wide, wide_missing) = apply_tokens("{{brand.logo_wide}}", &tcgf);
        assert!(wide_missing.is_empty() && wide.contains(r#"width="1024" height="256""#) && wide.contains("viewBox=\"0 0 3666 963\""));
        assert_eq!(missing, ["nope"]);
        let (dark, _) = apply_tokens("<g>{{brand.logo_dark}}</g>", &bc);
        assert!(dark.contains("<circle") && !dark.contains("&lt;"), "the dark logo goes in as markup, not text");
    }

    #[test]
    fn a_design_becomes_a_pdf_page_of_its_own_size() {
        let pdf = svg_to_pdf(r#"<svg xmlns="http://www.w3.org/2000/svg" width="612" height="792"><text x="72" y="72">Hi</text></svg>"#).unwrap();
        assert!(pdf.starts_with(b"%PDF"));
        let text = String::from_utf8_lossy(&pdf);
        assert!(text.contains("612") && text.contains("792"));
    }

    #[test]
    fn file_links_in_a_design_are_not_followed() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="100"><image xlink:href="/etc/passwd" width="10" height="10"/></svg>"#;
        assert!(svg_to_pdf(svg).is_ok());
    }

    #[test]
    fn a_saved_variant_keeps_its_base_and_changes_only_what_it_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().to_path_buf());
        let mut changes = Map::new();
        changes.insert("colors".into(), json!({"accent": "#c9a227"}));
        let saved = store.save("romans-guide", Some("beholding-christ"), &changes).unwrap();
        assert_eq!(saved.token("accent").as_deref(), Some("#c9a227"));
        assert_eq!(saved.token("primary").as_deref(), Some("#002e53"));
        assert!(store.list().iter().any(|p| p.id() == "romans-guide"));
        store.delete("romans-guide").unwrap();
        assert!(store.get("romans-guide").is_err());
    }

    #[test]
    fn a_bad_colour_is_refused_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().to_path_buf());
        let mut changes = Map::new();
        changes.insert("colors".into(), json!({"accent": "gold"}));
        assert!(store.save("x", None, &changes).is_err());
        assert!(store.get("x").is_err());
    }
}
