//! Reads the main text of a web page and leaves out menus, banners and other clutter.
//!
//! The page comes from a search result, so nothing in it is trusted: its size, its nesting and
//! the time to load it are limited, and the work grows only with the length of the page.

use std::sync::LazyLock;

use html5gum::{DefaultEmitter, StartTag, Token, Tokenizer};
use ib_core::ports::{PageReader, WebPage};
use ib_core::py;
use regex::Regex;

use crate::dates;
use crate::http::Http;

const USER_AGENT: &str = "Mozilla/5.0 (compatible; PolymarketCopilot/0.1; +https://polymarket.com)";
/// Deeper elements join the text of their parent.
const MAX_DEPTH: usize = 200;
/// A page with less text than this may keep its article inside a layout table.
const SHORT_TEXT: usize = 250;

pub struct WebPages(Option<Http>);

impl WebPages {
    pub fn new(enabled: bool) -> Self {
        Self(enabled.then(|| Http::for_pages(6.0, 20.0, USER_AGENT)))
    }
}

impl PageReader for WebPages {
    fn read(&self, url: &str) -> Option<WebPage> {
        let reply = self.0.as_ref()?.get(url, &[], None).and_then(|reply| reply.success()).ok();
        let is_text = |kind: &str| kind.contains("html") || kind.contains("xml") || kind.starts_with("text/");
        let Some(reply) = reply.filter(|reply| is_text(&reply.content_type)) else {
            return Some(WebPage { text: None, published_at: dates::published(url, "", "") });
        };
        let plain = reply.content_type.starts_with("text/plain");
        let text = main_text(&reply.text).or_else(|| plain.then(|| reply.text.clone()));
        let published_at = dates::published(url, &reply.text, text.as_deref().unwrap_or_default());
        Some(WebPage { text: text.filter(|text| !text.trim().is_empty()), published_at })
    }
}

/// One line per paragraph, heading and list item. `None` for text that is not a web page.
pub fn main_text(html: &str) -> Option<String> {
    let page = Page::parse(html);
    if !page.elements[1..]
        .iter()
        .any(|element| element.tag == "p" || CONTAINERS.contains(&element.tag.as_str()))
    {
        return None;
    }
    let main = page.main_element();
    let mut lines = page.lines_of(main, false);
    if length(&lines) < SHORT_TEXT {
        let with_tables = page.lines_of(main, true);
        if length(&with_tables) > length(&lines) {
            lines = with_tables;
        } else if page.elements[main].is_article {
            // The Python app's reader looks at such an article a second time and keeps both results.
            // That decides whether the article is long enough to use, so it is the same here.
            let again: Vec<_> = lines.iter().filter(|(_, heading)| !heading).cloned().collect();
            lines.extend(again);
        }
    }
    let text = lines.into_iter().map(|(line, _)| line).collect::<Vec<_>>().join("\n");
    (!text.is_empty()).then_some(text)
}

/// A line and whether it is a heading.
type Line = (String, bool);

fn length(lines: &[Line]) -> usize {
    lines.iter().map(|(line, _)| line.chars().count() + 1).sum::<usize>().saturating_sub(1)
}

enum Child {
    Text(String),
    Element(usize),
}

#[derive(Default)]
struct Element {
    tag: String,
    /// The class, id and role in lower case.
    names: String,
    is_article: bool,
    is_hidden: bool,
    parent: usize,
    children: Vec<Child>,
    dropped: bool,
    /// Characters inside, without spaces.
    size: usize,
    /// The same without links and dropped parts.
    prose: usize,
}

/// Elements in page order, so every parent comes before its children.
struct Page {
    elements: Vec<Element>,
}

const VOID: &[&str] =
    &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr"];
const NEVER_TEXT: &[&str] = &[
    "button", "canvas", "datalist", "head", "iframe", "math", "noscript", "object", "script", "select",
    "style", "svg", "template", "textarea", "title",
];
const CLUTTER: &[&str] = &["aside", "dialog", "figure", "footer", "label", "menu", "nav", "time"];
const CLUTTER_NAMES: &[&str] = &[
    "ad",
    "ads",
    "author",
    "banner",
    "byline",
    "comment",
    "comments",
    "complementary",
    "consent",
    "contentinfo",
    "copyright",
    "dialog",
    "editsection",
    "footer",
    "menu",
    "modal",
    "nav",
    "navbar",
    "navigation",
    "pager",
    "pagination",
    "popup",
    "promo",
    "reference",
    "related",
    "search",
    "share",
    "sharing",
    "signup",
    "social",
    "sponsored",
    "tag",
    "tags",
    "toc",
    "toolbar",
    "widget",
];
/// These count anywhere in a name, such as `SiteCookieNotice`.
const CLUTTER_PARTS: &[&str] = &[
    "advert",
    "article-meta",
    "breadcrumb",
    "cookie",
    "entry-meta",
    "newsletter",
    "paywall",
    "post-meta",
    "recommend",
    "sidebar",
    "subscri",
    "wp-meta",
];
const ARTICLE_NAMES: &[&str] = &[
    "articlebody",
    "articlecontent",
    "entrycontent",
    "mwparseroutput",
    "postbody",
    "postcontent",
    "storybody",
    "storycontent",
];
const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "body",
    "br",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "html",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];
/// Elements that can hold a whole article.
const CONTAINERS: &[&str] =
    &["article", "body", "center", "div", "form", "html", "main", "section", "table", "tbody", "td", "tr"];

fn is_heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// Open elements that a new `tag` closes by itself, and where the search for them ends.
fn closed_by(tag: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match tag {
        "li" => (&["li"], &["ul", "ol"]),
        "dt" | "dd" => (&["dt", "dd"], &["dl"]),
        "td" | "th" => (&["td", "th"], &["tr", "table"]),
        "tr" => (&["tr"], &["table"]),
        _ if BLOCKS.contains(&tag) && tag != "br" => (&["p", "h1", "h2", "h3", "h4", "h5", "h6"], CONTAINERS),
        _ => (&[], &[]),
    }
}

impl Page {
    fn parse(html: &str) -> Self {
        let mut emitter = DefaultEmitter::default();
        emitter.naively_switch_states(true);
        let mut elements = vec![Element { tag: "html".into(), ..Element::default() }];
        let mut open = vec![0];
        // The name of an element without readable text, while the page is inside it.
        let mut skipping: Option<Vec<u8>> = None;
        for Ok(token) in Tokenizer::new_with_emitter(html, emitter) {
            let parent = open.last().copied().unwrap_or(0);
            match token {
                Token::StartTag(tag) if skipping.is_none() => {
                    let element = Element::new(&tag, parent);
                    if NEVER_TEXT.contains(&element.tag.as_str()) {
                        skipping = (!tag.self_closing).then(|| tag.name.0.clone());
                        continue;
                    }
                    let (closes, limit) = closed_by(&element.tag);
                    for depth in (1..open.len()).rev() {
                        let above = elements[open[depth]].tag.as_str();
                        if closes.contains(&above) {
                            open.truncate(depth);
                            break;
                        }
                        if limit.contains(&above) {
                            break;
                        }
                    }
                    let is_void = VOID.contains(&element.tag.as_str());
                    if open.len() >= MAX_DEPTH && !is_void {
                        continue;
                    }
                    let parent = open.last().copied().unwrap_or(0);
                    let index = elements.len();
                    elements.push(Element { parent, ..element });
                    elements[parent].children.push(Child::Element(index));
                    if !is_void {
                        open.push(index);
                    }
                }
                Token::EndTag(tag) => {
                    if let Some(name) = &skipping {
                        // A page that never closes its head still has a body.
                        if *name == tag.name.0 {
                            skipping = None;
                        }
                    } else if let Some(depth) = (1..open.len())
                        .rev()
                        .find(|depth| elements[open[*depth]].tag.as_bytes() == tag.name.0)
                    {
                        open.truncate(depth);
                    }
                }
                Token::StartTag(tag) if skipping.as_deref() == Some(b"head") && tag.name.0 == b"body" => {
                    skipping = None;
                }
                Token::String(text) if skipping.is_none() => {
                    elements[parent].children.push(Child::Text(String::from_utf8_lossy(&text).into_owned()));
                }
                _ => {}
            }
        }
        let mut page = Self { elements };
        page.drop_clutter();
        page
    }

    fn drop_clutter(&mut self) {
        for index in (0..self.elements.len()).rev() {
            let own: usize = self.elements[index]
                .children
                .iter()
                .map(|child| match child {
                    Child::Text(text) => text.chars().filter(|c| !c.is_whitespace()).count(),
                    Child::Element(_) => 0,
                })
                .sum();
            self.elements[index].size += own;
            self.elements[index].prose = own;
            if index > 0 {
                let (size, parent) = (self.elements[index].size, self.elements[index].parent);
                self.elements[parent].size += size;
            }
        }
        let whole = self.elements[0].size;
        for index in 1..self.elements.len() {
            let element = &self.elements[index];
            let parent = &self.elements[element.parent];
            // A page can carry a name such as `has-sidebar` on the element around everything.
            let dropped = parent.dropped || (element.size * 2 < whole && element.is_clutter());
            self.elements[index].dropped = dropped;
        }
        for index in (1..self.elements.len()).rev() {
            let element = &self.elements[index];
            if !element.dropped && element.tag != "a" {
                let (prose, parent) = (element.prose, element.parent);
                self.elements[parent].prose += prose;
            }
        }
    }

    /// The marked article with at least half of the prose, or else the smallest element that
    /// holds nearly all of it.
    fn main_element(&self) -> usize {
        let whole = self.elements[0].prose;
        let marked = (0..self.elements.len())
            .filter(|index| self.elements[*index].is_article && !self.elements[*index].dropped)
            .rev()
            .max_by_key(|index| self.elements[*index].prose);
        if let Some(index) = marked.filter(|index| self.elements[*index].prose * 2 >= whole) {
            return index;
        }
        let mut main = 0;
        loop {
            let inside = self.elements[main].children.iter().find_map(|child| match child {
                Child::Element(index) => {
                    let element = &self.elements[*index];
                    let holds_most = !element.dropped && element.prose * 100 >= whole * 95 && whole > 0;
                    (holds_most && CONTAINERS.contains(&element.tag.as_str())).then_some(*index)
                }
                Child::Text(_) => None,
            });
            match inside {
                Some(index) => main = index,
                None => return main,
            }
        }
    }

    fn lines_of(&self, main: usize, with_tables: bool) -> Vec<Line> {
        let mut lines = Lines::default();
        self.write(main, with_tables, false, &mut lines);
        lines.end();
        // A heading with nothing under it belonged to something that was left out.
        while lines.done.last().is_some_and(|(_, heading)| *heading) {
            lines.done.pop();
        }
        lines.done
    }

    fn write(&self, index: usize, with_tables: bool, in_link: bool, lines: &mut Lines) {
        for child in &self.elements[index].children {
            let inner = match child {
                Child::Text(text) => {
                    lines.add(text, in_link);
                    continue;
                }
                Child::Element(inner) => *inner,
            };
            let element = &self.elements[inner];
            let tag = element.tag.as_str();
            let block = BLOCKS.contains(&tag);
            if block {
                lines.end();
            }
            if element.dropped || (tag == "table" && !with_tables) {
                continue;
            }
            lines.heading |= is_heading(tag);
            lines.item |= tag == "li";
            self.write(inner, with_tables, in_link || tag == "a", lines);
            if block {
                lines.end();
                // An empty item or heading must not mark the next line.
                (lines.heading, lines.item) = (false, false);
            }
        }
    }
}

impl Element {
    fn new(tag: &StartTag<()>, parent: usize) -> Self {
        let value = |name: &str| {
            let value = tag.attributes.get(name.as_bytes());
            value.map(|value| String::from_utf8_lossy(value).to_lowercase()).unwrap_or_default()
        };
        let name = String::from_utf8_lossy(&tag.name).into_owned();
        let names = format!("{} {} {}", value("class"), value("id"), value("role"));
        let joined: String = names.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
        let style = value("style").replace(' ', "");
        Self {
            is_article: name == "article"
                || value("itemprop") == "articlebody"
                || ARTICLE_NAMES.iter().any(|known| joined.contains(known)),
            is_hidden: tag.attributes.contains_key(&b"hidden"[..])
                || value("aria-hidden") == "true"
                || style.contains("display:none"),
            tag: name,
            names,
            parent,
            ..Self::default()
        }
    }

    fn is_clutter(&self) -> bool {
        self.is_hidden
            || CLUTTER.contains(&self.tag.as_str())
            || CLUTTER_PARTS.iter().any(|part| self.names.contains(part))
            || (self.tag != "article"
                && self.names.split(|c: char| !c.is_alphanumeric()).any(|name| CLUTTER_NAMES.contains(&name)))
    }
}

/// Collects text until a block ends, then keeps it as one line unless it is only links.
#[derive(Default)]
struct Lines {
    done: Vec<Line>,
    current: String,
    linked: usize,
    heading: bool,
    item: bool,
}

impl Lines {
    fn add(&mut self, text: &str, in_link: bool) {
        self.current.push_str(text);
        if in_link {
            self.linked += text.trim().len();
        }
    }

    fn end(&mut self) {
        // Soft hyphens and other characters that are never seen would only split words.
        static UNSEEN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"[\p{C}&&[^\s\x1c-\x1f]]").expect("a valid pattern"));
        let text = py::words(&UNSEEN.replace_all(&self.current, "")).collect::<Vec<_>>().join(" ");
        let only_links = !self.heading && self.linked * 10 >= text.len() * 8 && text.len() < 200;
        if !text.is_empty() && !only_links {
            let text = if self.item { format!("- {text}") } else { text };
            self.done.push((text, self.heading));
            self.item = false;
        }
        self.current.clear();
        self.linked = 0;
    }
}
