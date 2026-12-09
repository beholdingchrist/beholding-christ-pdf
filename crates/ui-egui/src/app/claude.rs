//! The Claude buttons: hand the open document to Claude Desktop, or open the user's Project there.
//!
//! The app never talks to Claude itself. Claude Desktop reaches the document through the app's MCP server
//! (`pdfcraft-cli mcp`), so these only open `claude://` links and put the starting message on the clipboard.

use super::PdfCraftApp;

/// The Project's address in Claude Desktop, once known (`claude://claude.ai/project/<id>`). The file
/// `claude-project.txt` in the settings folder, holding the Project's id or its web address, replaces it.
const PROJECT_LINK: Option<&str> = Some("claude://claude.ai/project/01a25c16-6e5b-7166-8635-586054c7e409");

/// Where Claude Desktop lists every Project, used until the user's own Project is known.
const PROJECTS_LINK: &str = "claude://claude.ai/projects";

/// Percent-encodes `text` for a `?q=` value: everything but unreserved characters becomes `%XX`.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The Project's id from what the user saved: the bare id, or the last part of its web address.
fn project_id(saved: &str) -> Option<String> {
    let id = saved.trim().trim_end_matches('/').rsplit('/').next()?.split(['?', '#']).next()?;
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')).then(|| id.to_owned())
}

/// The link that opens the user's Project, or the Projects list when it is not known yet.
fn project_link() -> String {
    #[cfg(not(target_arch = "wasm32"))]
    let saved = pdfcraft_brand::brands_dir()
        .and_then(|dir| dir.parent().map(|p| p.join("claude-project.txt")))
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| project_id(&text));
    #[cfg(target_arch = "wasm32")]
    let saved: Option<String> = None;
    match (saved, PROJECT_LINK) {
        (Some(id), _) => format!("claude://claude.ai/project/{id}"),
        (None, Some(link)) => link.to_owned(),
        (None, None) => PROJECTS_LINK.to_owned(),
    }
}

impl PdfCraftApp {
    /// The message that starts a chat about the document in front: its place on disk and the page on screen.
    fn claude_message(&self) -> Option<String> {
        let (index, id) = self.active_ids()?;
        let path = self.session.get(id)?.path.clone()?;
        let page = self.views.get(index).map_or(1, |view| view.current() + 1);
        Some(format!(
            "Use the pdf-studio tools to read the PDF I have open in Beholding Christ PDF Studio: {path} (I am on page {page}). \
             Read it first, then wait for my question."
        ))
    }

    /// Ask Claude about this document: opens a new chat in Claude Desktop that starts with the document's place.
    pub(crate) fn ask_claude(&mut self) {
        match self.claude_message() {
            Some(message) => self.open_url(&format!("claude://claude.ai/new?q={}", encode(&message))),
            None => self.notify(tl!("Save the document first, so Claude can find it on this computer.").to_string()),
        }
    }

    /// Opens the user's Project in Claude Desktop. Claude has no link that starts a chat inside a Project, so the
    /// starting message goes on the clipboard to paste into the new chat.
    pub(crate) fn open_claude_project(&mut self) {
        let copied = self.claude_message().is_some_and(|message| self.put_text(&message));
        if copied {
            self.notify(
                tl!("Opening your Project in Claude. The message about this document is copied: start a chat there and paste it.").to_string(),
            );
        }
        self.open_url(&project_link());
    }
}

#[cfg(test)]
mod tests {
    use super::{encode, project_id};

    #[test]
    fn encoded_text_has_no_characters_a_link_could_misread() {
        let encoded = encode("C:\\Docs\\a b&c?.pdf — page 3");
        assert!(encoded.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '%' | '-' | '_' | '.' | '~')));
        assert!(!encoded.contains(' ') && !encoded.contains('&'));
    }

    #[test]
    fn a_project_is_found_from_its_id_or_its_web_address() {
        assert_eq!(project_id("0198-abc\n").as_deref(), Some("0198-abc"));
        assert_eq!(project_id("https://claude.ai/project/0198-abc/").as_deref(), project_id("0198-abc").as_deref());
        assert_eq!(project_id("not an id"), None);
        assert_eq!(project_id(""), None);
    }
}
