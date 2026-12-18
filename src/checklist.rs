mod bindings;
mod ui5;
use bindings::{names_and_comments, naming};
use ui5::{calls, construct, module, visible};

use oxc_ast::{AstKind, ast::*};
use oxc_semantic::{AstNodes, IsGlobalReference, NodeId, Semantic};
use oxc_span::GetSpan;
use std::collections::{HashMap, HashSet};

use crate::{Report, Warning, script::global_path};

const HOOKS: [&str; 4] = ["onInit", "onBeforeRendering", "onAfterRendering", "onExit"];

pub fn url(value: &str) -> bool {
    ["http://", "https://", "//"]
        .iter()
        .any(|prefix| value.starts_with(prefix))
}

fn literal<'a>(expr: &Expression<'a>) -> Option<&'a str> {
    match expr.get_inner_expression() {
        Expression::StringLiteral(s) => s.value.as_str(),
        Expression::TemplateLiteral(s) if s.expressions.is_empty() => {
            s.quasis.first()?.value.cooked?.as_str()
        }
        _ => None,
    }
}

fn method<'a>(expr: &Expression<'a>) -> Option<&'a str> {
    expr.get_member_expr()?.static_property_name()?.as_str()
}

fn function_name<'a>(nodes: &AstNodes<'a>, id: NodeId) -> Option<&'a str> {
    let key = match nodes.parent_kind(id) {
        AstKind::ObjectProperty(p) => &p.key,
        AstKind::ObjectMethodProperty(p) => &p.key,
        AstKind::MethodDefinition(p) => &p.key,
        AstKind::PropertyDefinition(p) => &p.key,
        AstKind::VariableDeclarator(v) => return v.id.get_identifier_name().map(|n| n.as_str()),
        _ => {
            return nodes
                .kind(id)
                .as_function()?
                .id
                .as_ref()
                .map(|b| b.name.as_str());
        }
    };
    match key {
        PropertyKey::StaticIdentifier(key) => Some(key.name.as_str()),
        PropertyKey::StringLiteral(key) => key.value.as_str(),
        _ => None,
    }
}

fn function(nodes: &AstNodes, id: NodeId) -> Option<NodeId> {
    nodes
        .ancestor_ids(id)
        .find(|&a| nodes.kind(a).is_function_like())
}

fn in_loop(nodes: &AstNodes, id: NodeId) -> bool {
    for parent in nodes.ancestors(id) {
        if parent.kind().is_iteration_statement() {
            return true;
        }
        if parent.kind().is_function_like() {
            return matches!(nodes.parent_kind(parent.id()),AstKind::CallExpression(c)
                if matches!(method(&c.callee),Some("map"|"forEach"|"reduce"|"filter"|"flatMap"|"each")));
        }
    }
    false
}

fn check_statements(r: &mut Report, stmts: &[Statement]) {
    for pair in stmts.windows(2) {
        if matches!(
            pair[0],
            Statement::ReturnStatement(_)
                | Statement::ThrowStatement(_)
                | Statement::ContinueStatement(_)
                | Statement::BreakStatement(_)
        ) && !matches!(pair[1], Statement::FunctionDeclaration(_))
        {
            r.at(
                pair[1].span().start as usize,
                Warning,
                "unreachable-code",
                "Remove code after an unconditional control transfer.",
            );
        }
    }
}

#[derive(Default)]
struct Action {
    work: bool,
    progress: bool,
    feedback: bool,
}

fn bodies(sem: &Semantic, r: &mut Report, actions: &HashMap<NodeId, Action>) {
    let nodes = sem.nodes();
    let mut order = HashMap::new();
    for node in nodes.iter() {
        let AstKind::FunctionBody(body) = node.kind() else {
            continue;
        };
        check_statements(r, &body.statements);
        let id = nodes.parent_id(node.id());
        let parent = nodes.parent_id(id);
        let name = function_name(nodes, id);
        let at = nodes.kind(id).span().start as usize;
        if let Some(hook) = name.and_then(|name| HOOKS.iter().position(|&h| name == h)) {
            let last = order.entry(nodes.parent_id(parent)).or_insert(0);
            if hook < *last {
                r.at(
                    at,
                    Warning,
                    "lifecycle-order",
                    "Order hooks as onInit, onBeforeRendering, onAfterRendering and onExit.",
                );
            }
            *last = hook.max(*last);
        } else if let Some(action) = actions.get(&id)
            && action.work
            && !action.progress
            && name.is_some_and(|n| {
                n.starts_with("on") && n.chars().nth(2).is_some_and(char::is_uppercase)
            })
        {
            if action.feedback {
                r.at(
                    at,
                    Warning,
                    "busy-indicator",
                    "Check that this operation shows progress while waiting.",
                );
            } else {
                r.at(at,Warning,"action-feedback","Show immediate feedback for this operation, such as a busy state and error message.");
            }
        }
        if matches!(nodes.kind(parent),AstKind::CallExpression(c) if matches!(global_path(&c.callee,sem.scoping()).as_deref(),Some(["sap","ui","define"|"require"])))
        {
            continue;
        }
        let text = body.span.source_text(r.source);
        let max = r.project.policy.max_function_lines.unwrap_or(80);
        if text.lines().count() > max {
            r.at(
                at,
                Warning,
                "modularize",
                format!("This function exceeds {max} lines. Consider extracting helpers."),
            );
        }
        if body.statements.len() >= 3 {
            if let Some(first) = r.project.bodies.get(text) {
                r.at(
                    at,
                    Warning,
                    "duplicate-code",
                    format!("This body duplicates {first}. Consider a shared helper."),
                );
            } else {
                r.project.bodies.insert(
                    text.into(),
                    format!("{}:{}", r.file, r.lines.partition_point(|&p| p <= at)),
                );
            }
        }
    }
}

fn magic(r: &mut Report, expr: &Expression) {
    match expr {
        Expression::NumericLiteral(n) if n.value > 1.0 => r.at(
            n.span.start as usize,
            Warning,
            "prefer-constant",
            "Extract this comparison value to a named constant.",
        ),
        Expression::StringLiteral(s) if s.value.as_str().is_some_and(|s| s.len() > 1) => r.at(
            s.span.start as usize,
            Warning,
            "prefer-constant",
            "Use a named constant for this comparison value.",
        ),
        _ => {}
    }
}

fn check_member(sem: &Semantic, r: &mut Report, id: NodeId) {
    let nodes = sem.nodes();
    let kind = nodes.kind(id);
    let at = kind.span().start as usize;
    let parent = nodes.parent_kind(id);
    if let Some(member) = kind.as_member_expression_kind()
        && let Some(prop) = member.static_property_name().and_then(|v| v.as_str())
    {
        let object = member.object();
        if prop.starts_with('_')
            && !matches!(object.get_inner_expression(), Expression::ThisExpression(_))
        {
            r.at(
                at,
                Warning,
                "private-member",
                "Use a public API of the other object.",
            );
        }
        let global_object = object.is_global_reference(sem.scoping());
        let window = object.is_specific_id("window") && global_object;
        if window {
            r.at(
                at,
                Warning,
                "native-browser-api",
                "Prefer UI5 services and controls to direct window access.",
            );
        }
        if let AstKind::AssignmentExpression(assignment) = parent
            && assignment.left.span() == kind.span()
        {
            if (window || (object.is_specific_id("globalThis") && global_object))
                && !matches!(prop, "sap" | "location")
            {
                r.at(
                    at,
                    Warning,
                    "global-variable",
                    "Keep application state in a module or model.",
                );
            }
            if matches!(
                prop,
                "innerHTML" | "outerHTML" | "textContent" | "innerText" | "className"
            ) || method(object) == Some("style")
            {
                r.at(
                    at,
                    Warning,
                    "dom-manipulation",
                    "Set a UI5 property or style class instead of writing to the DOM.",
                );
            }
            if matches!(
                prop,
                "onclick" | "onchange" | "oninput" | "onkeydown" | "onsubmit"
            ) {
                r.at(at, Warning, "dom-events", "Use a UI5 control event.");
            }
            if matches!(prop, "location" | "href" | "hash" | "search")
                && matches!(
                    global_path(object, sem.scoping()).as_deref(),
                    Some(["window" | "location"] | ["window" | "document", "location"])
                )
            {
                r.at(
                    at,
                    Warning,
                    "use-routing",
                    "Navigate via the UI5 router instead of changing the browser URL.",
                );
                r.at(
                    at,
                    Warning,
                    "url-manipulation",
                    "Avoid changing location fields directly.",
                );
            }
            if matches!(object, Expression::ThisExpression(_)) {
                naming(r, prop, &assignment.right, at);
            }
            if is_text_property(prop) {
                visible(&assignment.right, r);
            }
        }
        if object.is_specific_id("sap") && object.is_global_reference(sem.scoping()) {
            let mut path = format!("sap.{prop}");
            for ancestor in nodes.ancestor_kinds(id) {
                let Some(part) = ancestor
                    .as_member_expression_kind()
                    .and_then(|m| m.static_property_name())
                    .and_then(|v| v.as_str())
                else {
                    break;
                };
                path.push('.');
                path.push_str(part);
            }
            r.namespace(at, &path);
        }
    }
}

fn is_text_property(name: &str) -> bool {
    matches!(
        name,
        "text"
            | "title"
            | "tooltip"
            | "placeholder"
            | "headerText"
            | "noDataText"
            | "description"
            | "label"
            | "message"
            | "valueStateText"
            | "confirmButtonText"
            | "cancelButtonText"
            | "subTitle"
            | "footerText"
            | "ariaLabel"
    )
}

pub fn check(sem: &Semantic, r: &mut Report) {
    names_and_comments(sem, r);
    let mut actions = HashMap::new();
    let mut strings = HashSet::new();
    let nodes = sem.nodes();
    if matches!(
        r.file.rsplit('/').next(),
        Some("Component.js" | "Component.ts")
    ) {
        r.project.component = Some(r.finding(
            0,
            Warning,
            "device-model",
            "Expose a named device model for responsive bindings.",
        ));
    }
    for n in nodes.iter() {
        let id = n.id();
        let kind = n.kind();
        let at = kind.span().start as usize;
        let parent = nodes.parent_kind(id);
        if kind.as_member_expression_kind().is_some() {
            check_member(sem, r, id);
        }
        match kind {
            AstKind::CallExpression(c) => calls(c, id, sem, r, &mut actions),
            AstKind::NewExpression(new) => construct(new, sem, r),
            AstKind::AwaitExpression(_) => {
                if let Some(f) = function(nodes, id) {
                    actions.entry(f).or_default().work = true;
                }
            }
            AstKind::ImportDeclaration(d) => {
                if let Some(name) = d.source.value.as_str() {
                    module(r, at, name, true, true);
                }
            }
            AstKind::ImportExpression(d) => {
                if let Some(name) = literal(&d.source) {
                    module(r, at, name, false, true);
                }
            }
            AstKind::Program(p) => check_statements(r, &p.body),
            AstKind::BlockStatement(b) => check_statements(r, &b.body),
            AstKind::SwitchCase(s) => {
                check_statements(r, &s.consequent);
                if let Some(expr) = &s.test {
                    magic(r, expr);
                }
            }
            AstKind::BinaryExpression(b) if b.operator.is_compare() || b.operator.is_equality() => {
                if !matches!(&b.left,Expression::UnaryExpression(u) if u.operator.is_typeof()) {
                    magic(r, &b.left);
                    magic(r, &b.right);
                }
            }
            AstKind::BinaryExpression(b) if b.operator.as_str() == "+" => {
                let url_base = b
                    .left
                    .get_identifier_reference()
                    .is_some_and(|i| i.name.as_str().to_ascii_lowercase().ends_with("url"));
                if url_base
                    || [&b.left, &b.right].iter().any(|expr| {
                        literal(expr).is_some_and(|v| {
                            url(v) || v.starts_with("/api/") || v.starts_with("/odata/")
                        })
                    })
                {
                    r.at(
                        at,
                        Warning,
                        "url-manipulation",
                        "Avoid concatenating URL components. Use a configured model or route.",
                    );
                }
            }
            AstKind::StringLiteral(s) => {
                let Some(value) = s.value.as_str() else {
                    continue;
                };
                if url(value) {
                    r.at(
                        at,
                        Warning,
                        "hardcoded-url",
                        "Move the endpoint to application configuration.",
                    );
                } else if value.len() >= 4
                    && value.chars().all(|c| c.is_ascii_uppercase() || c == '_')
                    && !matches!(
                        parent,
                        AstKind::BinaryExpression(_) | AstKind::SwitchCase(_)
                    )
                    && !strings.insert(value)
                {
                    r.at(
                        at,
                        Warning,
                        "prefer-constant",
                        "Extract the repeated string to a named constant.",
                    );
                }
            }
            AstKind::TemplateLiteral(t)
                if t.quasis.first().is_some_and(|q| url(q.value.raw.as_str())) =>
            {
                r.at(
                    at,
                    Warning,
                    "hardcoded-url",
                    "Move this URL template to a configured data source.",
                );
            }
            AstKind::VariableDeclarator(v) => {
                if let Some(name) = v.id.get_identifier_name()
                    && let Some(expr) = &v.init
                {
                    naming(r, name.as_str(), expr, at);
                    let gap = &r.source[v.id.span().end as usize..expr.span().start as usize];
                    if gap == "="
                        && !r
                            .project
                            .findings
                            .iter()
                            .rev()
                            .take_while(|f| f.file == r.file)
                            .any(|f| f.rule == "formatting")
                    {
                        r.at(
                            at,
                            Warning,
                            "formatting",
                            "Add spaces around assignments. Run your formatter.",
                        );
                    }
                }
            }
            AstKind::PropertyDefinition(p) => {
                if let (Some(name), Some(value)) = (p.key.static_name(), &p.value)
                    && let Some(name) = name.as_str()
                {
                    naming(r, name, value, at);
                }
            }
            AstKind::ObjectProperty(p) => {
                if let Some(name) = p.key.static_name()
                    && let Some(key) = name.as_str()
                {
                    if is_text_property(key) {
                        visible(&p.value, r);
                    } else if matches!(nodes.parent_kind(nodes.parent_id(id)), AstKind::VariableDeclarator(v)
                        if v.id.get_identifier_name().is_some_and(|name| name.as_str().starts_with('o')))
                        && !matches!(key, "id" | "key")
                    {
                        naming(r, key, &p.value, at);
                    }
                    if key == "busy"
                        && !matches!(&p.value, Expression::BooleanLiteral(v) if !v.value)
                        && let Some(f) = function(nodes, id)
                    {
                        actions.entry(f).or_default().progress = true;
                    }
                }
            }
            _ => {}
        }
    }
    bodies(sem, r, &actions);
}
