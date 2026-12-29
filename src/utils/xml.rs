//! Small owned XML DOM used by OVF/Azure metadata services.
//!
//! Python uses `untangle`, which exposes child elements and attributes via
//! attribute/item access with hyphens and namespace separators relaxed to
//! underscores.  [`XmlElement`] keeps raw names and offers untangle-style
//! normalized lookup helpers.

use crate::exception::{CloudbaseError, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct XmlElement {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub text: String,
    pub children: Vec<XmlElement>,
}

fn normalize(name: &str) -> String {
    name.replace([':', '-'], "_")
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

impl XmlElement {
    pub fn parse(xml: &str) -> Result<Self> {
        let doc = roxmltree::Document::parse(xml)
            .map_err(|err| CloudbaseError::Xml(err.to_string()))?;
        Ok(Self::from_node(doc.root_element()))
    }

    fn from_node(node: roxmltree::Node<'_, '_>) -> Self {
        let input = node.document().input_text();
        let tag = node.tag_name();
        // Preserve the raw qualified name (including any namespace prefix);
        // `lookup_prefix` is ambiguous when the default namespace and a
        // prefixed namespace share the same URI.
        let raw_range = node.range();
        let raw_slice = &input[raw_range.start..];
        let after_lt = raw_slice.strip_prefix('<').unwrap_or(raw_slice);
        let raw_qname: String = after_lt
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != '>' && *c != '/')
            .collect();
        let name = if raw_qname.is_empty() {
            tag.name().to_string()
        } else {
            raw_qname
        };

        let mut attributes = Vec::new();
        for attr in node.attributes() {
            let qname_range = attr.range_qname();
            let raw_attr_name = input
                .get(qname_range.clone())
                .map(ToString::to_string)
                .unwrap_or_default();
            let attr_name = if raw_attr_name.is_empty() {
                attr.name().to_string()
            } else {
                raw_attr_name
            };
            attributes.push((attr_name, attr.value().to_string()));
        }

        let mut text = String::new();
        for child in node.children() {
            if child.is_text() {
                if let Some(t) = child.text() {
                    text.push_str(t);
                }
            }
        }

        let children = node
            .children()
            .filter(|c| c.is_element())
            .map(Self::from_node)
            .collect();

        Self {
            name,
            attributes,
            text,
            children,
        }
    }

    fn matches_name(&self, requested: &str) -> bool {
        let req = normalize(requested);
        if normalize(&self.name) == req || normalize(local_name(&self.name)) == req {
            return true;
        }
        // Also match the suffix after a namespace separator when the request
        // includes the namespace prefix normalized differently.
        let norm_name = normalize(&self.name);
        norm_name.ends_with(&format!("_{req}")) || norm_name.ends_with(&format!(":{req}"))
    }

    /// Return the first child matching `name` (untangle-style attribute access).
    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|c| c.matches_name(name))
    }

    /// Return `self` when it matches `name`, otherwise look among children.
    /// This mirrors `untangle`'s document wrapper (e.g. `doc.Environment`
    /// refers to the root element when the root itself is `<Environment>`).
    pub fn child_or_self(&self, name: &str) -> Option<&XmlElement> {
        if self.matches_name(name) {
            Some(self)
        } else {
            self.child(name)
        }
    }

    /// Return all children matching `name` (untangle list access).
    pub fn children_named(&self, name: &str) -> Vec<&XmlElement> {
        self.children
            .iter()
            .filter(|c| c.matches_name(name))
            .collect()
    }

    /// Raw text of the first child matching `name` (untangle `.cdata`).
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.child(name).map(|c| c.text.clone())
    }

    /// Attribute lookup with exact name first, then normalized fallback.
    pub fn attr(&self, name: &str) -> Option<&str> {
        if let Some((_, value)) = self.attributes.iter().find(|(k, _)| k == name) {
            return Some(value.as_str());
        }
        let req = normalize(name);
        self.attributes
            .iter()
            .find(|(k, _)| normalize(k) == req)
            .map(|(_, v)| v.as_str())
    }

    /// The element's text content (like untangle's `.cdata`).
    pub fn cdata(&self) -> &str {
        &self.text
    }
}

/// Escape XML text content.
pub fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Escape an XML attribute value.
pub fn escape_xml_attr(value: &str) -> String {
    escape_xml_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
