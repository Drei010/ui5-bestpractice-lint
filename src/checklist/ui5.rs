use super::{Action, function, function_name, in_loop, literal, method, url};
use crate::{Report, Warning, script::global_path};
use oxc_ast::{AstKind, ast::*};
use oxc_semantic::{IsGlobalReference, NodeId, Semantic};
use oxc_span::GetSpan;
use std::collections::HashMap;

pub(super) fn module(r: &mut Report, at: usize, name: &str, eager: bool, es: bool) {
    r.namespace(at, name);
    if name == "jquery" || name.starts_with("jquery/") || name.starts_with("jquery-") {
        r.at(
            at,
            Warning,
            "ui5-jquery",
            "Use sap/ui/thirdparty/jquery from the active UI5 release.",
        );
    } else if !name.starts_with("sap/")
        && !name.starts_with("sap.")
        && !name.starts_with("@sap/")
        && ((es && !name.starts_with(['.', '/']))
            || !name.contains('/')
            || name.contains("thirdparty/")
            || name.contains("vendor/")
            || name.starts_with('@'))
    {
        r.library(at, name);
    }
    if eager
        && matches!(
            name,
            "sap/ui/table/Table"
                | "sap/ui/table/library"
                | "sap/m/Dialog"
                | "sap/m/Popover"
                | "sap/m/SelectDialog"
                | "sap/ui/comp/valuehelpdialog/ValueHelpDialog"
        )
    {
        r.at(
            at,
            Warning,
            "initial-dependencies",
            "Check whether this dependency can load on demand when the user opens the control.",
        );
    }
    if r.file.split('/').any(|part| part == "model")
        && (name.starts_with("sap/m/") || name.contains("/mvc/Controller"))
    {
        r.at(
            at,
            Warning,
            "mvc-separation",
            "Keep UI controls and controller dependencies out of the data model.",
        );
    }
}

pub(super) fn visible(expr: &Expression, r: &mut Report) {
    match expr.get_inner_expression() {
        Expression::TemplateLiteral(t) => {
            if t.quasis
                .iter()
                .any(|q| q.value.raw.as_str().contains(char::is_alphabetic))
            {
                r.at(
                    t.span.start as usize,
                    Warning,
                    "i18n-text",
                    "Use an i18n format string with placeholders for this message.",
                );
            }
        }
        Expression::BinaryExpression(b) if b.operator.as_str() == "+" => {
            visible(&b.left, r);
            visible(&b.right, r);
        }
        Expression::ConditionalExpression(e) => {
            visible(&e.consequent, r);
            visible(&e.alternate, r);
        }
        _ => {
            if let Some(value) = literal(expr) {
                r.text(expr.span().start as usize, value);
            }
        }
    }
}

fn is_core(expr: &Expression, sem: &Semantic) -> bool {
    let mut source = expr;
    if let Some(id) = expr
        .get_identifier_reference()
        .and_then(|i| i.reference_id.get())
        .and_then(|reference| sem.scoping().get_reference(reference).symbol_id())
        && let AstKind::VariableDeclarator(decl) = sem.symbol_declaration(id).kind()
        && let Some(init) = &decl.init
    {
        source = init;
    }
    matches!(source.get_inner_expression(),Expression::CallExpression(c) if global_path(&c.callee,sem.scoping()).as_deref()==Some(&["sap","ui","getCore"]))
}

// Resolve standard ES default imports and positional sap.ui.define factory arguments.
fn imported<'a>(expr: &Expression<'a>, sem: &Semantic<'a>) -> Option<&'a str> {
    let reference = expr.get_identifier_reference()?.reference_id.get()?;
    let symbol = sem.scoping().get_reference(reference).symbol_id()?;
    let decl = sem.symbol_declaration(symbol);
    let nodes = sem.nodes();
    let name = match nodes.parent_kind(decl.id()) {
        AstKind::ImportDeclaration(import) => import.source.value.as_str()?,
        AstKind::FormalParameters(params) => {
            let index = params
                .items
                .iter()
                .position(|p| p.span == decl.kind().span())?;
            let function = nodes.parent_id(nodes.parent_id(decl.id()));
            let AstKind::CallExpression(call) = nodes.parent_kind(function) else {
                return None;
            };
            if !matches!(
                global_path(&call.callee, sem.scoping()).as_deref(),
                Some(["sap", "ui", "define" | "require"])
            ) {
                return None;
            }
            let deps = call
                .arguments
                .iter()
                .find_map(|a| match a.as_expression()? {
                    Expression::ArrayExpression(a) => Some(a),
                    _ => None,
                })?;
            literal(deps.elements.get(index)?.as_expression()?)?
        }
        _ => return None,
    };
    name.strip_prefix("sap/")?.rsplit('/').next()
}

pub(super) fn calls<'a>(
    call: &CallExpression<'a>,
    id: NodeId,
    sem: &Semantic<'a>,
    r: &mut Report,
    actions: &mut HashMap<NodeId, Action>,
) {
    let nodes = sem.nodes();
    let path = global_path(&call.callee, sem.scoping());
    let at = call.span.start as usize;
    let arg = |i: usize| call.arguments.get(i).and_then(|a| a.as_expression());
    let first = arg(0);
    let member = call.callee.get_member_expr();
    let object = member.map(|m| m.object());
    let owner = object
        .and_then(|o| imported(o, sem))
        .or_else(|| {
            object.and_then(|o| {
                o.get_identifier_reference()
                    .map(|i| i.name.as_str())
                    .or_else(|| method(o))
            })
        })
        .unwrap_or_default();
    let name = method(&call.callee)
        .or_else(|| {
            call.callee
                .get_identifier_reference()
                .map(|s| s.name.as_str())
        })
        .unwrap_or_default();
    let enclosing = function(nodes, id);
    let handler = enclosing.and_then(|id| function_name(nodes, id));
    match path.as_deref() {
        Some(["console", "log"] | ["window", "console", "log"]) => r.at(
            at,
            Warning,
            "no-console-log",
            "Remove the debug output or use sap/base/Log.",
        ),
        Some(["alert" | "prompt" | "confirm"]) => r.at(
            at,
            Warning,
            "native-browser-api",
            "Use a UI5 message dialog instead of a browser dialog.",
        ),
        Some(["sap", "ui", "define" | "require"]) => {
            if let Some(Expression::ArrayExpression(deps)) = first
                .filter(|v| matches!(v, Expression::ArrayExpression(_)))
                .or_else(|| arg(1))
            {
                for item in &deps.elements {
                    if let Some(value) = item.as_expression().and_then(literal) {
                        module(
                            r,
                            item.span().start as usize,
                            value,
                            name == "define",
                            false,
                        );
                    }
                }
            }
        }
        Some(["require"]) => {
            if let Some(value) = first.and_then(literal) {
                module(r, at, value, true, true);
            }
        }
        Some(
            ["window", "open"]
            | ["location", "assign" | "replace"]
            | ["window", "location", "assign" | "replace"]
            | ["history", "pushState" | "replaceState"]
            | ["window", "history", "pushState" | "replaceState"],
        ) => {
            r.at(
                at,
                Warning,
                "use-routing",
                "Use UI5 routing for app navigation. Check external links separately.",
            );
        }
        _ => {}
    }
    if matches!(name, "to" | "toDetail" | "toMaster")
        && (owner.to_ascii_lowercase().ends_with("app")
            || owner.to_ascii_lowercase().contains("navcontainer"))
    {
        r.at(
            at,
            Warning,
            "use-routing",
            "Navigate to a named route through the UI5 router.",
        );
    }
    if name == "getText"
        && let Some(key) = first.and_then(literal)
    {
        r.key(at, key);
    }
    if name == "setModel" {
        if arg(1)
            .and_then(literal)
            .is_some_and(|n| n.eq_ignore_ascii_case("device"))
        {
            r.project.device = true;
        }
        if object.is_some_and(|o| is_core(o, sem)) {
            r.at(
                at,
                Warning,
                "no-core-model",
                "Attach the model to the component or view instead of the global Core.",
            );
        }
    }
    if matches!(
        name,
        "loadFragment" | "xmlfragment" | "jsfragment" | "htmlfragment" | "fragment"
    ) || (owner == "Fragment" && name == "load")
    {
        if handler == Some("onInit") {
            r.at(
                at,
                Warning,
                "lazy-fragment",
                "Load and cache the fragment when the user first requests it.",
            );
        }
        if matches!(name, "jsfragment" | "htmlfragment")
            || matches!(first,Some(Expression::ObjectExpression(o)) if o.properties.iter().any(|p|
            matches!(p,ObjectPropertyKind::ObjectProperty(prop) if prop.key.is_specific_id("type") && matches!(literal(&prop.value),Some("JS"|"HTML")))))
        {
            r.at(at, Warning, "xml-fragment", "Use an XML fragment.");
        }
    }
    if matches!(
        name,
        "update"
            | "modify"
            | "delete"
            | "remove"
            | "updateEntry"
            | "deleteEntry"
            | "UPDATE"
            | "DELETE"
            | "MODIFY"
    ) && in_loop(nodes, id)
    {
        r.at(
            at,
            Warning,
            "write-in-loop",
            "Collect changes and submit them in a batch outside the loop.",
        );
    }
    let jquery = object.is_some_and(|o| match o {
        Expression::CallExpression(c) => {
            c.callee.is_specific_id("$")
                || c.callee.is_specific_id("jQuery")
                || method(&c.callee) == Some("$")
        }
        Expression::Identifier(i) => i.name.as_str().starts_with('$'),
        _ => false,
    });
    if matches!(
        name,
        "addEventListener" | "attachEvent" | "attachBrowserEvent"
    ) || jquery && matches!(name, "on" | "bind" | "click" | "change" | "keypress")
    {
        r.at(
            at,
            Warning,
            "dom-events",
            "Use a UI5 control event instead of attaching a DOM event.",
        );
    }
    if matches!(
        name,
        "appendChild"
            | "removeChild"
            | "replaceChild"
            | "insertBefore"
            | "insertAdjacentHTML"
            | "replaceChildren"
            | "setAttribute"
    ) || jquery
        && matches!(
            name,
            "append" | "html" | "prepend" | "remove" | "empty" | "css" | "replaceWith"
        )
    {
        r.at(
            at,
            Warning,
            "dom-manipulation",
            "Use control properties and aggregations instead of mutating the DOM.",
        );
    }
    let message = matches!(
        name,
        "setText"
            | "setTitle"
            | "setPlaceholder"
            | "setTooltip"
            | "setHeaderText"
            | "setValueStateText"
            | "setNoDataText"
            | "setDescription"
    ) || matches!(owner, "MessageToast" | "MessageBox")
        && matches!(
            name,
            "show" | "alert" | "success" | "error" | "information" | "warning" | "confirm"
        );
    if message && let Some(expr) = first {
        visible(expr, r);
    }
    if let Some(function) = enclosing {
        let action = actions.entry(function).or_default();
        action.work |= matches!(
            name,
            "fetch"
                | "ajax"
                | "read"
                | "loadData"
                | "submitChanges"
                | "submitBatch"
                | "requestObject"
                | "requestContexts"
                | "callFunction"
        );
        action.progress |= name == "setProperty"
            && first
                .and_then(literal)
                .is_some_and(|s| s.to_ascii_lowercase().ends_with("/busy"))
            && !matches!(arg(1),Some(Expression::BooleanLiteral(v)) if !v.value)
            || matches!(
                name,
                "setPercentValue" | "showBusyIndicator" | "setProgress"
            )
            || name == "setBusy"
                && !matches!(first,Some(Expression::BooleanLiteral(v)) if !v.value)
            || matches!(owner, "BusyIndicator" | "BusyDialog") && matches!(name, "show" | "open");
        action.feedback |= matches!(owner, "MessageBox" | "MessageToast" | "MessageManager")
            || matches!(name, "setValueState" | "setValueStateText");
    }
    if matches!(
        name,
        "fetch" | "ajax" | "loadData" | "open" | "getJSON" | "setHref" | "setSrc" | "redirect"
    ) && let Some(expr) = first
    {
        if literal(expr).is_some_and(|v| !url(v) && v.starts_with('/')) {
            r.at(
                expr.span().start as usize,
                Warning,
                "hardcoded-url",
                "Use an app data source or resource URL.",
            );
        } else if matches!(
            expr,
            Expression::BinaryExpression(_) | Expression::TemplateLiteral(_)
        ) && literal(expr).is_none()
        {
            r.at(
                expr.span().start as usize,
                Warning,
                "url-manipulation",
                "Build requests via the model or router instead of constructing URLs by hand.",
            );
        }
    }
    if matches!(name, "setTimeout" | "setInterval")
        && let Some(Expression::NumericLiteral(n)) = arg(1)
        && n.value > 1.
    {
        r.at(
            n.span.start as usize,
            Warning,
            "prefer-constant",
            "Give this delay a named constant.",
        );
    }
    if r.file.contains(".controller.")
        && matches!(path.as_deref(), Some(["fetch"] | ["$" | "jQuery", "ajax"]))
        || r.file.split('/').any(|part| part == "model")
            && matches!(name, "byId" | "getView" | "addStyleClass" | "setVisible")
        || r.file.contains(".view.")
            && matches!(
                name,
                "getModel" | "setModel" | "read" | "fetch" | "ajax" | "submitChanges"
            )
    {
        r.at(
            at,
            Warning,
            "mvc-separation",
            "Separate the data model, presentation and controller logic.",
        );
    }
}

pub(super) fn construct<'a>(n: &NewExpression<'a>, sem: &Semantic<'a>, r: &mut Report) {
    let name = imported(&n.callee, sem)
        .or_else(|| method(&n.callee))
        .or_else(|| n.callee.get_identifier_reference().map(|i| i.name.as_str()))
        .unwrap_or_default();
    let at = n.span.start as usize;
    if name == "ODataModel"
        && let Some(expr) = n.arguments.first().and_then(|a| a.as_expression())
    {
        let service = if let Expression::ObjectExpression(obj) = expr {
            obj.properties.iter().find_map(|item| match item {
                ObjectPropertyKind::ObjectProperty(p)
                    if p.key.static_name()?.as_str() == Some("serviceUrl") =>
                {
                    literal(&p.value)
                }
                _ => None,
            })
        } else {
            literal(expr)
        };
        if let Some(service) = service {
            if !url(service) {
                r.at(
                    at,
                    Warning,
                    "hardcoded-url",
                    "Configure this OData service in manifest.json.",
                );
            }
            r.service(at, service);
        }
    }
    if matches!(
        name,
        "Dialog" | "Popover" | "ResponsivePopover" | "SelectDialog"
    ) {
        r.at(
            at,
            Warning,
            "dialog-fragment",
            "Consider creating this control in an XML fragment.",
        );
    }
    if matches!(name, "XMLHttpRequest" | "ActiveXObject")
        && n.callee.is_global_reference(sem.scoping())
    {
        r.at(
            at,
            Warning,
            "native-browser-api",
            "Use the UI5 data model or an application service for this request.",
        );
    }
}
