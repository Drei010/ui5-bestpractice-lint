use oxc_allocator::Allocator;
use oxc_ast::{AstKind, ast::Expression};
use oxc_parser::Parser;
use oxc_semantic::{IsGlobalReference, Scoping, SemanticBuilder};
use oxc_span::{GetSpan, SourceType};

use crate::{Error, Report, Warning};

// Only follow static accesses on globals. A parameter named sap is application code.
pub(crate) fn global_path<'a>(mut expr: &Expression<'a>, scopes: &Scoping) -> Option<Vec<&'a str>> {
    let mut path = Vec::new();
    while let Some(member) = expr.get_member_expr() {
        path.push(member.static_property_name()?.as_str()?);
        expr = member.object();
    }
    let Expression::Identifier(id) = expr.get_inner_expression() else {
        return None;
    };
    if !id.is_global_reference(scopes) {
        return None;
    }
    path.push(id.name.as_str());
    path.reverse();
    Some(path)
}

pub fn check(filename: &str, report: &mut Report) {
    let arena = Allocator::default();
    let source_type = SourceType::from_path(filename)
        .unwrap_or_default()
        .with_unambiguous(true);
    let parsed = Parser::new(&arena, report.source, source_type).parse();
    if let Some(err) = parsed.diagnostics.first() {
        let offset = err
            .labels
            .first()
            .map_or(0, |label| label.offset() as usize);
        report.at(offset, Error, "syntax", err.message.as_ref());
        return;
    }
    let result = SemanticBuilder::new_compiler()
        .with_build_nodes(true)
        .build(&parsed.program);
    if let Some(err) = result.diagnostics.first() {
        let offset = err
            .labels
            .first()
            .map_or(0, |label| label.offset() as usize);
        report.at(offset, Error, "syntax", err.message.as_ref());
        return;
    }
    crate::checklist::check(&result.semantic, report);
    let nodes = result.semantic.nodes();
    let scopes = result.semantic.scoping();
    let mut defined = false;
    for node in nodes.iter() {
        let call = match node.kind() {
            AstKind::NewExpression(new) => {
                if let Some(path) = global_path(&new.callee, scopes)
                    && matches!(path.as_slice(), ["sap", _, _, ..])
                {
                    report.at(
                        new.callee.span().start as usize,
                        Warning,
                        "no-global-constructor",
                        format!(
                            "Import {} and instantiate the local constructor.",
                            path.join("/")
                        ),
                    );
                }
                continue;
            }
            AstKind::CallExpression(call) => call,
            _ => continue,
        };
        let Some(path) = global_path(&call.callee, scopes) else {
            continue;
        };
        let start = call.span.start as usize;
        match path.as_slice() {
            ["sap", "ui", "requireSync"] | ["jQuery" | "$", "sap", "require"] => {
                report.at(start, Error, "no-sync-require",
                    "Declare the dependency in sap.ui.define or load it asynchronously with sap.ui.require.");
            }
            ["jQuery" | "$", "sap", _, ..] => {
                report.at(
                    start,
                    Warning,
                    "no-jquery-sap",
                    format!(
                        "Replace {} with the corresponding UI5 module.",
                        path.join(".")
                    ),
                );
            }
            ["sap", "ui", "getCore"] => {
                report.at(
                    start,
                    Warning,
                    "no-get-core",
                    "Use the relevant UI5 module directly. For a view control, use this.byId().",
                );
            }
            ["sap", "ui", "define"] => {
                if defined {
                    report.at(
                        start,
                        Error,
                        "single-define",
                        "Keep only one sap.ui.define per file.",
                    );
                }
                defined = true;
                let mut parents = nodes
                    .ancestor_kinds(node.id())
                    .skip_while(|kind| matches!(kind, AstKind::ParenthesizedExpression(_)));
                if !matches!(
                    (parents.next(), parents.next()),
                    (
                        Some(AstKind::ExpressionStatement(_)),
                        Some(AstKind::Program(_))
                    )
                ) {
                    report.at(
                        start,
                        Error,
                        "top-level-define",
                        "Move sap.ui.define to the top level of the file.",
                    );
                }
                if let Some(name) = call.arguments.first().and_then(|arg| arg.as_expression())
                    && matches!(
                        name.get_inner_expression(),
                        Expression::StringLiteral(_) | Expression::TemplateLiteral(_)
                    )
                {
                    report.at(
                        name.span().start as usize,
                        Warning,
                        "anonymous-define",
                        "Remove the explicit module name. UI5 derives it from the file path.",
                    );
                }
            }
            [
                "sap",
                "m" | "ui" | "f" | "base" | "tnt" | "uxap",
                ..,
                class,
                _,
            ] if class.starts_with(char::is_uppercase) => {
                let module = path[..path.len() - 1].join("/");
                report.at(
                    start,
                    Warning,
                    "no-global-call",
                    format!("Import {module} and call the method on the local module."),
                );
            }
            ["sap", "ui", factory] => {
                let replacement = match *factory {
                    "view" | "jsview" | "htmlview" | "jsonview" | "xmlview" => {
                        "View.create or XMLView.create"
                    }
                    "fragment" | "xmlfragment" | "jsfragment" | "htmlfragment" => {
                        "Controller.loadFragment or Fragment.load"
                    }
                    "component" => "Component.create or Component.get",
                    "controller" => "Controller.create or a controller module",
                    _ => continue,
                };
                report.at(
                    start,
                    Warning,
                    "no-legacy-factory",
                    format!("Replace sap.ui.{factory} with {replacement}."),
                );
            }
            _ => {}
        }
    }
}
