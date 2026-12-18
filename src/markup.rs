use crate::{Report, Warning};
use cssparser::{Parser, Token};
use html5gum::{DefaultEmitter, Token as Html, Tokenizer};

pub fn html(r: &mut Report) {
    let mut emitter = DefaultEmitter::<usize>::new_with_span();
    emitter.naively_switch_states(true);
    let mut inline = false;
    let mut body = false;
    let mut elements = 0;
    for token in Tokenizer::new_with_emitter(r.source, emitter).flatten() {
        match token {
            Html::StartTag(tag) => {
                let at = tag.span.start;
                let attr = |key: &[u8]| {
                    tag.attributes
                        .get(key)
                        .map(|v| String::from_utf8_lossy(&v.value).to_string())
                        .unwrap_or_default()
                };
                if tag.name.as_slice() == b"body" {
                    body = true;
                }
                if body {
                    elements += 1;
                }
                if tag.attributes.keys().any(|k| k.starts_with(b"on")) {
                    r.at(
                        at,
                        Warning,
                        "dom-events",
                        "Use a UI5 control event instead of an inline HTML handler.",
                    );
                }
                if tag.name.as_slice() != b"script" {
                    continue;
                }
                let src = attr(b"src");
                let kind = attr(b"type");
                inline = src.is_empty()
                    && (kind.is_empty() || kind == "module" || kind.contains("javascript"));
                let path = src.split(['?', '#']).next().unwrap_or_default();
                if src.is_empty() || path.ends_with("/sap-ui-core.js") || path == "sap-ui-core.js" {
                    continue;
                }
                let filename = path.rsplit('/').next().unwrap_or_default();
                if filename.to_ascii_lowercase().starts_with("jquery") {
                    r.at(at,Warning,"ui5-jquery","Remove the separate jQuery script. Use sap/ui/thirdparty/jquery from this UI5 release.");
                } else if crate::checklist::url(&src)
                    || path.contains("vendor/")
                    || path.contains("thirdparty/")
                {
                    r.library(at, path);
                }
                if crate::checklist::url(&src) {
                    r.at(
                        at,
                        Warning,
                        "hardcoded-url",
                        "Configure external script locations outside the HTML entry point.",
                    );
                }
            }
            Html::String(text) if inline && !text.iter().all(u8::is_ascii_whitespace) => {
                r.at(
                    text.span.start,
                    Warning,
                    "minimal-index",
                    "Move inline JavaScript to a module and bootstrap with ComponentSupport.",
                );
                inline = false;
            }
            Html::EndTag(tag) if tag.name.as_slice() == b"script" => inline = false,
            _ => {}
        }
    }
    if elements > 12 {
        r.at(
            0,
            Warning,
            "minimal-index",
            "Move application markup out of index.html into a UI5 view.",
        );
    }
}

pub fn css(r: &mut Report) {
    selectors(&mut Parser::new(r.source), r, 0);
}

#[derive(Default)]
struct Selector {
    at: Option<usize>,
    scoped: bool,
    class: bool,
    pseudo: bool,
    element: Option<usize>,
    generated: Option<usize>,
    control: Option<usize>,
}

impl Selector {
    fn check(&self, r: &mut Report) {
        let Some(start) = self.at else { return };
        if let Some(at) = self.control {
            r.at(
                at,
                Warning,
                "css-control-class",
                "Style your own class instead of overriding UI5 control internals.",
            );
        }
        if let Some(at) = self.element {
            r.at(
                at,
                Warning,
                "css-dom-element",
                "Target an app-specific style class instead of a DOM element name.",
            );
        }
        if let Some(at) = self.generated {
            r.at(
                at,
                Warning,
                "css-generated-id",
                "Replace this generated UI5 ID selector with a stable style class.",
            );
        }
        if !self.scoped {
            r.at(
                start,
                Warning,
                "css-namespace",
                "Scope this selector with an application-specific class prefix.",
            );
        }
    }
}

fn selectors(p: &mut Parser<'_>, r: &mut Report, depth: usize) {
    let mut selector = Selector::default();
    let mut at_rule = None;
    loop {
        let at = p.position().byte_index();
        let Ok(token) = p.next_including_whitespace_and_comments() else {
            break;
        };
        match token {
            Token::Comment(_) => continue,
            Token::WhiteSpace(_) => {
                selector.class = false;
                selector.pseudo = false;
                continue;
            }
            Token::AtKeyword(word) => {
                at_rule = Some(matches!(
                    &**word,
                    "media" | "layer" | "supports" | "container" | "scope"
                ))
            }
            Token::Semicolon => {
                at_rule = None;
                selector = Selector::default();
            }
            Token::CurlyBracketBlock => {
                if at_rule == Some(true) && depth < 32 {
                    let _: Result<(), cssparser::ParseError<()>> = p.parse_nested_block(|block| {
                        selectors(block, r, depth + 1);
                        Ok(())
                    });
                } else if at_rule.is_none() {
                    selector.check(r);
                }
                at_rule = None;
                selector = Selector::default();
            }
            _ if at_rule.is_some() => continue,
            Token::Comma => {
                selector.check(r);
                selector = Selector::default();
            }
            _ => {
                selector.at.get_or_insert(at);
                match token {
                    Token::Ident(s) if selector.class => {
                        if s.strip_prefix("sap")
                            .is_some_and(|s| s.starts_with(char::is_uppercase))
                        {
                            selector.control = Some(at);
                        } else {
                            let prefixes = &r.project.policy.css_prefixes;
                            selector.scoped |= if prefixes.is_empty() {
                                s.contains(['-', '_']) || s.chars().skip(1).any(char::is_uppercase)
                            } else {
                                prefixes.iter().any(|prefix| s.starts_with(prefix.as_str()))
                            };
                        }
                    }
                    Token::Ident(_) if !selector.pseudo => selector.element = Some(at),
                    Token::IDHash(id)
                        if id.starts_with("__")
                            || id.contains("--")
                            || id.starts_with("application-") =>
                    {
                        selector.generated = Some(at)
                    }
                    _ => {}
                }
                selector.class = matches!(token, Token::Delim('.'));
                selector.pseudo = matches!(token, Token::Colon);
            }
        }
    }
}
