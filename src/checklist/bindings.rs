use super::{AstKind, Expression, Report, Semantic, Warning};
use crate::Error;
use oxc_span::GetSpan;
use std::{collections::HashSet, sync::LazyLock};
static BUILTINS: LazyLock<HashSet<&str>> =
    LazyLock::new(|| include_str!("../browser-globals.txt").lines().collect());
pub(super) fn names_and_comments(sem: &Semantic, r: &mut Report) {
    let mut globals = HashSet::new();
    for comment in sem.comments() {
        let content = comment.content_span().source_text(r.source).trim();
        if let Some(names) = content
            .strip_prefix("global ")
            .or_else(|| content.strip_prefix("globals "))
        {
            for name in names.split(',') {
                if let Some(word) = name.split([':', ' ']).find(|s| !s.is_empty()) {
                    globals.insert(word);
                }
            }
        }
        if !comment.is_line() {
            continue;
        }
        let at = comment.span.start as usize;
        let before = r.source[..at].rsplit('\n').next().unwrap_or("").trim();
        let after = r.source[comment.span.end as usize..]
            .trim_start()
            .lines()
            .next()
            .unwrap_or_default();
        let code = if before.is_empty() { after } else { before };
        let words = |s: &str| {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        };
        let summary = words(content);
        let statement = words(code.trim_start_matches("this."));
        if summary.len() >= 5
            && (summary == statement || (summary.len() >= 8 && statement.starts_with(&summary)))
        {
            r.at(
                at,
                Warning,
                "redundant-comment",
                "Explain the reason for the code or remove the restatement.",
            );
        }
    }
    let nodes = sem.nodes();
    let scopes = sem.scoping();
    for (name, refs) in scopes.root_unresolved_references() {
        let name = name.as_str();
        if BUILTINS.contains(name)
            || globals.contains(name)
            || r.project.policy.globals.iter().any(|g| g == name)
            || matches!(
                name,
                "sap"
                    | "jQuery"
                    | "$"
                    | "arguments"
                    | "QUnit"
                    | "sinon"
                    | "module"
                    | "require"
                    | "exports"
                    | "__dirname"
                    | "__filename"
                    | "process"
                    | "Buffer"
                    | "global"
            )
        {
            continue;
        }
        for reference in refs {
            let reference = scopes.get_reference(*reference);
            if !reference.is_value() {
                continue;
            }
            let id = reference.node_id();
            if matches!(nodes.parent_kind(id),AstKind::UnaryExpression(u) if u.operator.is_typeof())
            {
                continue;
            }
            r.at(
                nodes.kind(id).span().start as usize,
                Error,
                "undeclared-variable",
                format!("Declare or import '{name}', or list it as a known global."),
            );
        }
    }

    for symbol in scopes.symbol_ids() {
        let flags = scopes.symbol_flags(symbol);
        if flags.is_ambient()
            || !(flags.is_variable()
                || flags.is_function()
                || flags.is_class()
                || flags.is_import())
        {
            continue;
        }
        let declaration = sem.symbol_declaration(symbol);
        if matches!(declaration.kind(),AstKind::Function(f) if f.is_expression())
            || matches!(declaration.kind(), AstKind::CatchParameter(_))
        {
            continue;
        }
        let name = scopes.symbol_name(symbol);
        let start = scopes.symbol_span(symbol).start as usize;
        let root = scopes.symbol_scope_id(symbol) == scopes.root_scope_id();
        if root
            && sem.source_type().is_script()
            && !r.file.ends_with(".cjs")
            && !r.file.ends_with(".mjs")
            && !r.file.ends_with(".ts")
        {
            r.at(
                start,
                Warning,
                "global-variable",
                format!("Keep '{name}' inside a UI5 module instead of script scope."),
            );
        }
        if name.starts_with('_')
            || globals.contains(name)
            || (root
                && nodes.ancestor_kinds(declaration.id()).any(|a| {
                    matches!(
                        a,
                        AstKind::ExportDeclaration(_)
                            | AstKind::ExportDefaultDeclaration(_)
                            | AstKind::ExportNamedDeclaration(_)
                    )
                }))
        {
            continue;
        }
        if !sem
            .symbol_references(symbol)
            .any(|reference| reference.is_read() || reference.is_type())
        {
            r.at(
                start,
                Warning,
                "unused-binding",
                format!(
                    "Remove unused binding '{name}' or prefix intentional placeholders with _."
                ),
            );
        }
    }
}

pub(super) fn naming(r: &mut Report, name: &str, expr: &Expression, at: usize) {
    if r.project.policy.hungarian_notation == Some(false)
        || name.len() < 2
        || !name.contains(char::is_lowercase)
    {
        return;
    }
    let prefix = match expr.get_inner_expression() {
        Expression::StringLiteral(_) | Expression::TemplateLiteral(_) => "s",
        Expression::BooleanLiteral(_) => "b",
        Expression::NumericLiteral(n) if n.value.fract() == 0.0 => "i",
        Expression::NumericLiteral(_) => "f",
        Expression::ArrayExpression(_) => "a",
        Expression::ObjectExpression(_) | Expression::NewExpression(_) => "o",
        Expression::RegExpLiteral(_) => "r",
        _ => return,
    };
    let name = name.trim_start_matches('_');
    if !name
        .strip_prefix(prefix)
        .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with(char::is_uppercase))
        && !(prefix == "o"
            && name.starts_with('m')
            && name.chars().nth(1).is_some_and(char::is_uppercase))
    {
        r.at(
            at,
            Warning,
            "hungarian-notation",
            format!("Consider the '{prefix}' type prefix for '{name}'."),
        );
    }
}
