mod checklist;
mod manifest;
mod markup;
mod script;
mod xml;

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
#[serde(rename_all = "lowercase")]
enum Severity {
    Error,
    Warning,
}
use Severity::{Error, Warning};

#[derive(Serialize)]
struct Finding {
    file: String,
    line: usize,
    column: usize,
    severity: Severity,
    rule: &'static str,
    message: String,
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
struct Policy {
    approved_libraries: Vec<String>,
    forbidden_namespaces: Vec<String>,
    css_prefixes: Vec<String>,
    globals: Vec<String>,
    max_function_lines: Option<usize>,
    hungarian_notation: Option<bool>,
}

// One instance per UI5 app. Keep only facts needed by cross-file checks.
#[wasm_bindgen]
#[derive(Default)]
pub struct Project {
    policy: Policy,
    findings: Vec<Finding>,
    keys: HashSet<String>,
    references: Vec<(String, Finding)>,
    bundle: bool,
    manifest: bool,
    routes: bool,
    views: Vec<Finding>,
    device: bool,
    component: Option<Finding>,
    services: HashSet<String>,
    bodies: HashMap<String, String>,
}

struct Report<'a> {
    file: &'a str,
    source: &'a str,
    lines: Vec<usize>,
    project: &'a mut Project,
}

impl Report<'_> {
    fn finding(
        &self,
        offset: usize,
        severity: Severity,
        rule: &'static str,
        message: impl Into<String>,
    ) -> Finding {
        let offset = self.source.floor_char_boundary(offset);
        let line = self.lines.partition_point(|&start| start <= offset);
        let column = self.source[self.lines[line - 1]..offset].chars().count() + 1;
        Finding {
            file: self.file.into(),
            line,
            column,
            severity,
            rule,
            message: message.into(),
        }
    }

    fn at(
        &mut self,
        offset: usize,
        severity: Severity,
        rule: &'static str,
        message: impl Into<String>,
    ) {
        let finding = self.finding(offset, severity, rule, message);
        self.project.findings.push(finding);
    }

    fn syntax(&mut self, line: usize, column: usize, message: String) {
        self.project.findings.push(Finding {
            file: self.file.into(),
            line: line.max(1),
            column: column.max(1),
            severity: Error,
            rule: "syntax",
            message,
        });
    }

    fn key(&mut self, at: usize, key: &str) {
        let key = key.trim();
        if key.is_empty() || key.contains(['{', '}']) {
            return;
        }
        let f = self.finding(
            at,
            Warning,
            "missing-i18n-key",
            format!("Check '{key}' in the app's base i18n.properties bundle."),
        );
        self.project.references.push((key.into(), f));
    }

    fn service(&mut self, at: usize, url: &str) {
        let service = url
            .split('?')
            .next()
            .unwrap_or_default()
            .trim_end_matches('/');
        if !service.is_empty() && !self.project.services.insert(service.into()) {
            self.at(
                at,
                Warning,
                "one-odata-model",
                "Reuse the existing model for this OData service.",
            );
        }
    }

    fn namespace(&mut self, at: usize, name: &str) {
        let dotted = name.replace('/', ".");
        if [
            "sap.ui.commons",
            "sap.ui.ux3",
            "sap.ca",
            "sap.me",
            "sap.makit",
        ]
        .into_iter()
        .chain(
            self.project
                .policy
                .forbidden_namespaces
                .iter()
                .map(String::as_str),
        )
        .any(|prefix| {
            dotted == prefix
                || dotted
                    .strip_prefix(prefix)
                    .is_some_and(|tail| tail.starts_with('.'))
        }) {
            self.at(
                at,
                Warning,
                "restricted-namespace",
                format!("Replace the deprecated or restricted namespace in {name}."),
            );
        }
    }

    fn library(&mut self, at: usize, name: &str) {
        if !self
            .project
            .policy
            .approved_libraries
            .iter()
            .any(|approved| {
                name == approved
                    || name
                        .strip_prefix(approved)
                        .is_some_and(|tail| tail.starts_with('/'))
            })
        {
            self.at(
                at,
                Warning,
                "library-approval",
                format!("Verify team approval for {name} before including it."),
            );
        }
    }

    fn text(&mut self, at: usize, value: &str) {
        if !value.contains('{') && value.contains(char::is_alphabetic) {
            self.at(
                at,
                Warning,
                "i18n-text",
                "Move the visible text into the i18n resource bundle.",
            );
        }
    }

    fn common(&mut self, name: &str, rel: &str) {
        let mut start = 0;
        for line in self.source.split_inclusive('\n') {
            let line_text = line.trim_end_matches(['\r', '\n']);
            let indent = line_text.len() - line_text.trim_start().len();
            let prefix = &line_text[..indent];
            let mixed = prefix.contains('\t') && prefix.contains(' ');
            let trailing = line_text.len() > line_text.trim_end().len();
            if mixed || trailing {
                self.at(
                    start,
                    Warning,
                    "formatting",
                    "Remove trailing spaces and mixed tab/space indentation. Run your formatter.",
                );
                break;
            }
            start += line.len();
        }
        if name.contains(".fragment.") && !name.ends_with(".fragment.xml") {
            self.at(
                0,
                Warning,
                "xml-fragment",
                "Define this fragment in an XML fragment file.",
            );
        }
        if self.file.split('/').any(|d| d == "test" || d == "tests") {
            return;
        }
        if rel.is_empty() {
            return;
        }
        let folder = rel.split('/').next().unwrap_or_default();
        let expected: &[&str] = if name.contains(".controller.") {
            &["controller"][..]
        } else if name.contains(".view.") {
            &["view"]
        } else if name.contains(".fragment.") {
            &["fragment", "view", "fragments"]
        } else if name.ends_with(".css") {
            &["css"]
        } else if name.ends_with(".properties") {
            &["i18n"]
        } else if matches!(
            name,
            "manifest.json" | "index.html" | "Component.js" | "Component.ts"
        ) && rel != name
        {
            &["."]
        } else {
            return;
        };
        if !expected.contains(&folder) {
            self.at(
                0,
                Warning,
                "file-location",
                format!("Place {name} in webapp/{}.", expected.join(" or webapp/")),
            );
        }
    }
}

#[wasm_bindgen]
impl Project {
    #[wasm_bindgen(constructor)]
    pub fn new(config: &str) -> Result<Project, String> {
        let policy: Policy =
            serde_json::from_str(config).map_err(|e| format!("Invalid configuration: {e}"))?;
        if policy.max_function_lines == Some(0)
            || policy
                .css_prefixes
                .iter()
                .chain(&policy.approved_libraries)
                .chain(&policy.forbidden_namespaces)
                .chain(&policy.globals)
                .any(|s| s.trim().is_empty())
        {
            return Err("Use a positive line limit and nonempty configuration entries.".into());
        }
        Ok(Self {
            policy,
            ..Self::default()
        })
    }

    pub fn lint(&mut self, file: &str, source: &str, location: &str) {
        let source = source.strip_prefix('\u{feff}').unwrap_or(source);
        let name = file.rsplit('/').next().unwrap_or(file);
        let mut r = Report {
            file,
            source,
            project: self,
            lines: std::iter::once(0)
                .chain(source.match_indices('\n').map(|(i, _)| i + 1))
                .collect(),
        };
        r.common(name, location);
        match name {
            "manifest.json" => manifest::check(&mut r),
            "index.html" => markup::html(&mut r),
            "i18n.properties" => {
                self.bundle = true;
                for line in source
                    .lines()
                    .map(str::trim_start)
                    .filter(|s| !s.starts_with(['#', '!']) && !s.is_empty())
                {
                    if let Some(key) = line.split(['=', ':', ' ', '\t']).next() {
                        self.keys.insert(key.into());
                    }
                }
            }
            _ if name.ends_with(".css") => markup::css(&mut r),
            _ if name.ends_with(".xml") => xml::check(&mut r),
            _ if name.ends_with(".html")
                || name.ends_with(".json")
                || name.ends_with(".properties") => {}
            _ => script::check(name, &mut r),
        }
    }

    pub fn finish(mut self) -> String {
        if self.bundle || self.manifest {
            self.findings.extend(
                self.references
                    .into_iter()
                    .filter_map(|(key, f)| (!self.keys.contains(&key)).then_some(f)),
            );
        }
        if self.manifest && !self.routes && self.views.len() > 1 {
            self.findings.push(self.views.remove(1));
        }
        if !self.device
            && let Some(f) = self.component
        {
            self.findings.push(f);
        }
        self.findings
            .sort_by(|a, b| (&a.file, a.line, a.column).cmp(&(&b.file, b.line, b.column)));
        serde_json::to_string(&self.findings).expect("diagnostics are JSON serializable")
    }
}
