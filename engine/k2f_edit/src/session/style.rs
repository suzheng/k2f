//! Roles and variants from the open theme. Text nodes only.

use k2f_core::NodeContent;

use crate::error::EditError;

use super::EditSession;

const NOT_TEXT: &[&str] = &[
    "document",
    "section",
    "table",
    "form_field",
    "math",
    "code_block",
    "rule",
    "image",
    "list_item",
];

impl EditSession {
    /// Theme roles a text node can take, besides the fixed Body and Heading commands.
    pub fn style_roles(&self) -> Vec<String> {
        let mut roles: Vec<String> = self
            .vocab
            .roles
            .keys()
            .filter(|role| !NOT_TEXT.contains(&role.as_str()))
            .filter(|role| role.as_str() != "body" && role.as_str() != "h1")
            .cloned()
            .collect();
        roles.sort();
        roles
    }

    /// Variants of the caret node's role, in name order.
    pub fn style_variants(&self) -> Vec<String> {
        let Some(role) = self.caret_role() else {
            return Vec::new();
        };
        let mut names: Vec<String> = self
            .vocab
            .roles
            .get(&role)
            .map(|entry| entry.variants.keys().cloned().collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    pub fn caret_role(&self) -> Option<String> {
        let id = self.caret.as_ref()?.node_id.as_str();
        k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            id,
        )
        .map(|node| node.role.clone())
    }

    pub fn set_caret_role(&mut self, role: &str) -> Result<(), EditError> {
        let id = self.caret_id()?;
        self.set_role(&id, role, None)
    }

    pub fn set_caret_variant(&mut self, variant: &str) -> Result<(), EditError> {
        let id = self.caret_id()?;
        let role = self
            .caret_role()
            .ok_or_else(|| EditError::Rejected("format commands need a caret".into()))?;
        if !k2f_core::find_in_trees(
            &self.package.root,
            &self.package.manifest.running_blocks,
            &id,
        )
        .is_some_and(|node| matches!(node.content, NodeContent::Text(_)))
        {
            return Err(EditError::Rejected(
                "format commands need a text paragraph".into(),
            ));
        }
        self.set_role(&id, &role, Some(variant))
    }

    fn caret_id(&self) -> Result<String, EditError> {
        self.caret
            .as_ref()
            .map(|caret| caret.node_id.clone())
            .ok_or(EditError::NoCaret)
    }
}
