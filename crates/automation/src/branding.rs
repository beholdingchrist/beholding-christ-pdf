//! Beholding Christ PDF Studio: brand profiles and branded designs (reports, infographics,
//! cover pages) as automation tools. The profiles and the SVG conversion live in
//! `pdfcraft-brand`; this module checks arguments, reads logo files through the automation
//! roots and puts the designed pages into a document or a new file.

use pdfcraft_brand::{BrandError, COLOR_SLOTS, Store};

use super::error::{Result, ToolError, failed};
use super::json::Args;
use super::paths::read_input;
use super::{Arc, Automation, CombineSource, Edit, Value, json};

/// Most pages one `report_insert` call makes.
pub(crate) const MAX_REPORT_PAGES: usize = 50;

fn brand_err(e: BrandError) -> ToolError {
    match e {
        BrandError::Unknown(_) | BrandError::Invalid(_) => ToolError::InvalidArgs(e.to_string()),
        BrandError::Io(_) => failed(e),
    }
}

/// The placeholders a design can use, for the listing tools.
fn token_help() -> Value {
    let mut tokens: Vec<String> = COLOR_SLOTS.iter().map(|s| format!("{{{{brand.{s}}}}}")).collect();
    tokens.extend(
        ["heading_font", "body_font", "name", "footer", "website", "tagline", "palette.<name>", "logo", "logo_dark", "logo_wide", "logo_wide_dark"]
            .iter()
            .map(|s| format!("{{{{brand.{s}}}}}")),
    );
    json!({
        "tokens": tokens,
        "logo": "{{brand.logo}} is the logo's drawing on a 256×256 canvas: place it with <g transform=\"translate(x y) scale(s)\">{{brand.logo}}</g>. Use {{brand.logo_dark}} on dark or primary-colour backgrounds. {{brand.logo_wide}} and {{brand.logo_wide_dark}} are the horizontal logos on a 1024×256 canvas. Each logo is centred in its canvas and falls back to the closest version the profile has.",
    })
}

impl Automation {
    pub(crate) fn brand_list(&mut self) -> Result<Value> {
        let store = Store::default();
        let brands: Vec<Value> = store.list().iter().map(pdfcraft_brand::Profile::summary).collect();
        let mut out = json!({ "brands": brands });
        if let (Some(obj), Value::Object(help)) = (out.as_object_mut(), token_help()) {
            obj.extend(help);
        }
        Ok(out)
    }

    pub(crate) fn brand_get(&mut self, a: &Args) -> Result<Value> {
        let profile = Store::default().get(a.str("id")?).map_err(brand_err)?;
        let mut out = json!({ "brand": Value::Object(profile.0) });
        if let (Some(obj), Value::Object(help)) = (out.as_object_mut(), token_help()) {
            obj.extend(help);
        }
        Ok(out)
    }

    pub(crate) fn brand_save(&mut self, a: &Args) -> Result<Value> {
        let id = a.str("id")?;
        let based_on = a.opt_str("based_on")?;
        let mut changes = serde_json::Map::new();
        for key in
            ["name", "colors", "palette", "fonts", "footer", "website", "tagline", "logo_svg", "logo_dark_svg", "logo_wide_svg", "logo_wide_dark_svg"]
        {
            if let Some(v) = a.get(key) {
                changes.insert(key.into(), v.clone());
            }
        }
        if let Some(p) = a.opt_str("logo_path")? {
            let path = self.resolve(p, false)?;
            let bytes = read_input(&path)?;
            let svg = String::from_utf8(bytes).map_err(|_| ToolError::InvalidArgs("logo_path must be an SVG file".into()))?;
            if !svg.contains("<svg") {
                return Err(ToolError::InvalidArgs("logo_path must be an SVG file".into()));
            }
            changes.insert("logo_svg".into(), json!(svg));
        }
        let saved = Store::default().save(id, based_on, &changes).map_err(brand_err)?;
        Ok(json!({ "saved": saved.summary() }))
    }

    pub(crate) fn brand_delete(&mut self, a: &Args) -> Result<Value> {
        let id = a.str("id")?;
        Store::default().delete(id).map_err(brand_err)?;
        let restored = pdfcraft_brand::builtin().iter().any(|p| p.id() == id);
        Ok(json!({ "deleted": id, "builtin_restored": restored }))
    }

    /// `report_insert`: SVG designs → PDF pages, inserted into `doc` at `at` (default: after
    /// the last page) or delivered as a new document / `out` file.
    pub(crate) fn report_insert(&mut self, a: &Args) -> Result<Value> {
        let designs = a.strs("pages")?;
        if designs.is_empty() || designs.len() > MAX_REPORT_PAGES {
            return Err(ToolError::InvalidArgs(format!("pages must list 1 to {MAX_REPORT_PAGES} SVG designs")));
        }
        let profile = match a.opt_str("brand")? {
            Some(id) => Some(Store::default().get(id).map_err(brand_err)?),
            None => None,
        };
        let title = a.opt_str("title")?.unwrap_or("Report");
        let mut missing: Vec<String> = vec![];
        let mut warnings: Vec<String> = vec![];
        let mut sources: Vec<CombineSource> = Vec::with_capacity(designs.len());
        for (i, svg) in designs.iter().enumerate() {
            let filled = match &profile {
                Some(p) => {
                    let (svg, gaps) = pdfcraft_brand::apply_tokens(svg, p);
                    for g in gaps {
                        if !missing.contains(&g) {
                            missing.push(g);
                        }
                    }
                    svg
                }
                None => (*svg).to_owned(),
            };
            if filled.contains("{{brand.") && profile.is_none() {
                return Err(ToolError::InvalidArgs("the designs use {{brand.…}} placeholders: pass brand (see brand_list)".into()));
            }
            let (pdf, lost) = pdfcraft_brand::svg_to_pdf_checked(&filled).map_err(|e| ToolError::InvalidArgs(format!("pages[{i}]: {e}")))?;
            if lost > 0 {
                warnings.push(format!("page {}: {lost} text element(s) were left out because no installed font matches their font-family; add a generic family such as serif or sans-serif", i + 1));
            }
            sources.push((format!("{title} {}", i + 1), Arc::new(pdf), None));
        }
        if !missing.is_empty() {
            return Err(ToolError::InvalidArgs(format!(
                "the brand has no value for {}: set it with brand_save or use another placeholder",
                missing.iter().map(|m| format!("{{{{brand.{m}}}}}")).collect::<Vec<_>>().join(", ")
            )));
        }
        let bytes = if sources.len() == 1 {
            sources.pop().map(|s| s.1).ok_or_else(|| failed("no pages"))?
        } else {
            let passwords = vec![None; sources.len()];
            self.session.combine_unlocked_reporting(&sources, &passwords, pdfcraft_organize::FieldConflicts::Rename).map_err(failed)?.bytes
        };
        let made = designs.len();
        let mut result = if a.get("doc").is_some() {
            let at = match self.opt_position(a, "at")? {
                Some(at) => at,
                None => self.doc(a)?.info.pages.len(),
            };
            let mut out = self.apply(
                a,
                Edit::InsertPagesFrom { name: title.to_owned(), bytes, pages: None, at, field_conflicts: pdfcraft_organize::FieldConflicts::Rename },
            )?;
            out["inserted_at"] = json!(at + 1);
            out
        } else {
            self.deliver(a, title, bytes)?
        };
        result["pages_made"] = json!(made);
        if !warnings.is_empty() {
            let mut all: Vec<Value> = result.get("warnings").and_then(Value::as_array).cloned().unwrap_or_default();
            all.extend(warnings.into_iter().map(Value::from));
            result["warnings"] = Value::Array(all);
        }
        Ok(result)
    }
}

/// The desktop app beside this program (`pdfcraft.exe` next to `pdfcraft-cli.exe`), or the one
/// `BCPDF_APP_EXE` names.
fn desktop_app() -> Option<std::path::PathBuf> {
    if let Some(exe) = std::env::var_os("BCPDF_APP_EXE").filter(|v| !v.is_empty()) {
        return Some(exe.into());
    }
    let name = if cfg!(windows) { "pdfcraft.exe" } else { "pdfcraft" };
    let here = std::env::current_exe().ok()?;
    Some(here.parent()?.join(name)).filter(|p| p.is_file())
}

impl Automation {
    /// `app_show`: open a file in the user's Beholding Christ PDF Studio window. A running app
    /// takes the file as a new tab (or focuses its tab); otherwise the app starts with it.
    pub(crate) fn app_show(&mut self, a: &Args) -> Result<Value> {
        let path = self.resolve(a.str("path")?, false)?;
        if !path.is_file() {
            return Err(ToolError::InvalidArgs(format!("no file at {}", path.display())));
        }
        let app = desktop_app().ok_or_else(|| failed("the desktop app was not found next to pdfcraft-cli; set BCPDF_APP_EXE to its path"))?;
        std::process::Command::new(&app)
            // An absolute path never starts with '-', and a launch that only names files is the
            // one the running app takes over (single_instance.rs).
            .arg(&path)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .map_err(|e| failed(format!("couldn't start {}: {e}", app.display())))?;
        Ok(json!({
            "shown": path.to_string_lossy(),
            "note": "The app opens the file in a tab, or focuses its tab if it is already open. Changes saved to this file later reload in the window by themselves.",
        }))
    }
}
