use std::collections::HashSet;

use roxmltree::{Document, Node};

use crate::{Error, Report, Warning};

fn is_control(node: Node<'_, '_>) -> bool {
    let tag = node.tag_name();
    matches!(
        tag.namespace(),
        Some(
            "sap.m"
                | "sap.f"
                | "sap.tnt"
                | "sap.uxap"
                | "sap.ui.table"
                | "sap.ui.layout"
                | "sap.ui.layout.form"
                | "sap.ui.unified"
                | "sap.ui.comp.valuehelpdialog"
        )
    ) && tag.name().starts_with(char::is_uppercase)
}

// A template in a bound aggregation is cloned once per row.
fn in_template(node: Node<'_, '_>) -> bool {
    node.ancestors().any(|child| {
        let Some(parent) = child.parent_element() else {
            return false;
        };
        let bound = |name| {
            parent
                .attribute(name)
                .is_some_and(|v| v.trim().starts_with('{'))
        };
        if child.tag_name().name().starts_with(char::is_lowercase) {
            bound(child.tag_name().name())
        } else {
            ["items", "rows", "cells", "content", "columns"]
                .into_iter()
                .any(bound)
        }
    })
}

pub fn check(report: &mut Report) {
    let doc = match Document::parse(report.source) {
        Ok(doc) => doc,
        Err(err) => {
            report.syntax(
                err.pos().row as usize,
                err.pos().col as usize,
                err.to_string(),
            );
            return;
        }
    };
    let view = report.file.ends_with(".view.xml");
    if view {
        let f = report.finding(
            doc.root_element().range().start,
            Warning,
            "use-routing",
            "Multiple views found. Declare app navigation routes in manifest.json.",
        );
        report.project.views.push(f);
    }
    let mut ids = HashSet::new();
    let mut namespaces = HashSet::new();
    for node in doc.descendants().filter(Node::is_element) {
        let pos = node.range().start;
        for ns in node.namespaces() {
            if namespaces.insert(ns.uri()) {
                report.namespace(pos, ns.uri());
            }
        }
        let name = node.tag_name().name();
        if node.has_tag_name(("sap.ui.core", "Fragment"))
            && node.attribute("type").is_some_and(|v| v != "XML")
        {
            report.at(pos, Warning, "xml-fragment", "Use an XML fragment.");
        }
        for attr in node.attributes() {
            for part in attr.value().split("{i18n>").skip(1) {
                if let Some((key, _)) = part.split_once('}') {
                    report.key(attr.range().start, key);
                }
            }
        }
        if !is_control(node) {
            continue;
        }
        if view
            && matches!(
                name,
                "Dialog"
                    | "Popover"
                    | "ResponsivePopover"
                    | "SelectDialog"
                    | "TableSelectDialog"
                    | "ValueHelpDialog"
            )
        {
            report.at(
                pos,
                Warning,
                "dialog-fragment",
                "Move the dialog or popover to a lazy-loaded XML fragment.",
            );
        }
        if matches!(
            name,
            "Page"
                | "Panel"
                | "Table"
                | "VBox"
                | "HBox"
                | "App"
                | "Shell"
                | "List"
                | "Dialog"
                | "FlexBox"
        ) && node.attribute("width").is_some_and(|width| {
            width
                .trim()
                .strip_suffix("px")
                .and_then(|s| s.parse::<f64>().ok())
                .is_some_and(|px| px > 360.0)
        }) {
            report.at(
                pos,
                Warning,
                "responsive-layout",
                "Use a flexible container width that fits narrow screens.",
            );
        }
        match node.attribute_node("id") {
            Some(attr) if !attr.value().trim().is_empty() && !attr.value().contains('{') => {
                if !ids.insert(attr.value()) {
                    report.at(
                        attr.range().start,
                        Error,
                        "unique-id",
                        format!(
                            "Give this {name} a unique ID. '{}' is already in use.",
                            attr.value()
                        ),
                    );
                }
            }
            _ if !in_template(node) => report.at(
                node.range().start,
                Warning,
                "stable-id",
                format!("Give {name} a stable local ID for testing and adaptation."),
            ),
            _ => {}
        }

        for attr in node.attributes().filter(|a| a.namespace().is_none()) {
            let value = attr.value().trim();
            if value.is_empty() || (value.starts_with('{') && value.ends_with('}')) {
                continue;
            }
            match attr.name() {
                "text" | "title" | "tooltip" | "placeholder" | "headerText" | "noDataText"
                | "label" | "description" | "subTitle" | "valueStateText" | "intro"
                | "confirmButtonText" | "cancelButtonText" | "header" | "footerText"
                | "ariaLabel" | "alt" | "additionalText"
                    if value.contains(char::is_alphabetic) =>
                {
                    report.at(
                        attr.range().start,
                        Warning,
                        "i18n-text",
                        format!(
                            "Move {}.{} into a resource bundle and bind it through i18n.",
                            name,
                            attr.name()
                        ),
                    );
                }
                "href" | "src" if crate::checklist::url(value) => {
                    report.at(
                        attr.range().start,
                        Warning,
                        "hardcoded-url",
                        "Bind the URL to a configured resource or destination.",
                    );
                }
                "press" | "change" | "liveChange" | "select" | "selectionChange" | "itemPress"
                | "search" | "submit" | "navButtonPress" | "valueHelpRequest" => {
                    let handler = value.split('(').next().unwrap_or_default().trim();
                    if !handler.is_empty()
                        && handler
                            .chars()
                            .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
                    {
                        report.at(
                            attr.range().start,
                            Warning,
                            "controller-handler",
                            format!("Use .{handler} to resolve this handler on the controller."),
                        );
                    }
                }
                _ => {}
            }
        }
    }
}
