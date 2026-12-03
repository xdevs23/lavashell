// SPDX-License-Identifier: GPL-3.0-only
// https://doc.rust-lang.org/reference/conditional-compilation.html
use super::{TestConfiguration, TestHook, is_test_feature};
use crate::attributes::{CodeKind, attribute_kind, code_kind, names};
use crate::error::Error;
use crate::findings::Finding;
use crate::modules::Source;
use crate::rules::contains_template_variable;
use proc_macro2::{Delimiter, Ident, Span, TokenStream, TokenTree};
use syn::ext::IdentExt;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, Expr, ExprLit, ItemMod, Lit, Macro, Meta, Path, Token};

const CONFIGURATION: &str = "cfg";
const CONFIGURED_ATTRIBUTE: &str = "cfg_attr";
const FEATURE_OPTION: &str = "feature";
const COMBINATORS: [&str; 3] = ["any", "all", "not"];
const MODULE_KEYWORD: &str = "mod";
const CRATE_VARIABLE: &str = "crate";

pub(super) fn condition_findings(source: &Source) -> Result<Vec<Finding>, Error> {
    let mut conditions = TestConditions::default();
    conditions.visit_file(&source.syntax);
    if let Some(error) = conditions.error {
        return Err(Error::ParseSource {
            path: source.path.clone(),
            source: error,
        });
    }
    Ok((conditions.hooks.into_iter())
        .map(|(line, hook)| Finding {
            path: source.path.clone(),
            line: Some(line),
            rule: hook.into(),
        })
        .collect())
}

fn condition_hooks(condition: &Meta) -> syn::Result<Vec<TestHook>> {
    match condition {
        Meta::Path(path) => Ok((test_configuration(path).into_iter())
            .map(|configuration| TestHook::Condition { configuration })
            .collect()),
        Meta::NameValue(option) if names(&option.path, FEATURE_OPTION) => Ok(match &option.value {
            Expr::Lit(ExprLit {
                lit: Lit::Str(feature),
                ..
            }) if is_test_feature(&feature.value()) => vec![TestHook::FeatureCondition {
                feature: feature.value(),
            }],
            _ => Vec::new(),
        }),
        Meta::List(list) if COMBINATORS.iter().any(|name| names(&list.path, name)) => {
            let mut hooks = Vec::new();
            for nested in list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)? {
                hooks.extend(condition_hooks(&nested)?);
            }
            Ok(hooks)
        }
        Meta::NameValue(_) | Meta::List(_) => Ok(Vec::new()),
    }
}

fn test_configuration(path: &Path) -> Option<TestConfiguration> {
    TestConfiguration::named(&path.get_ident()?.unraw().to_string())
}

fn invokes_configuration_macro(path: &Path) -> bool {
    (path.segments.last()).is_some_and(|segment| segment.ident.unraw() == CONFIGURATION)
}

fn attribute_hooks(attribute: &Meta) -> syn::Result<Vec<TestHook>> {
    let Meta::List(list) = attribute else {
        return Ok(Vec::new());
    };
    if names(&list.path, CONFIGURATION) {
        condition_hooks(&list.parse_args()?)
    } else if names(&list.path, CONFIGURED_ATTRIBUTE) {
        let arguments = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
        let mut arguments = arguments.iter();
        let mut hooks = match arguments.next() {
            Some(condition) => condition_hooks(condition)?,
            None => Vec::new(),
        };
        for configured in arguments {
            hooks.extend(attribute_hooks(configured)?);
        }
        Ok(hooks)
    } else {
        Ok(Vec::new())
    }
}

pub(super) fn dependency_condition_hooks(name: &str, target: &str) -> syn::Result<Vec<TestHook>> {
    if !target.starts_with(CONFIGURATION) {
        return Ok(Vec::new());
    }
    Ok((attribute_hooks(&syn::parse_str(target)?)?.into_iter())
        .filter_map(|hook| match hook {
            TestHook::Condition { configuration } => Some(TestHook::DependencyCondition {
                name: name.to_owned(),
                configuration,
            }),
            _ => None,
        })
        .collect())
}

fn is_condition_name(name: &Ident) -> bool {
    let name = name.unraw();
    name == CONFIGURATION || name == CONFIGURED_ATTRIBUTE
}

fn is_template_variable(token: &TokenTree) -> bool {
    matches!(token, TokenTree::Punct(dollar) if dollar.as_char() == '$')
}

#[derive(Default)]
struct TestConditions {
    hooks: Vec<(usize, TestHook)>,
    error: Option<syn::Error>,
}

impl TestConditions {
    fn report(&mut self, span: Span, hooks: syn::Result<Vec<TestHook>>) {
        match hooks {
            Ok(hooks) => {
                let line = span.start().line;
                self.hooks
                    .extend(hooks.into_iter().map(|hook| (line, hook)));
            }
            Err(error) => match &mut self.error {
                Some(first) => first.combine(error),
                None => self.error = Some(error),
            },
        }
    }

    fn report_template(&mut self, span: Span) {
        self.report(span, Ok(vec![TestHook::TemplateCondition]));
    }

    fn scan(&mut self, tokens: TokenStream) {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        let mut index = 0;
        while let Some(token) = tokens.get(index) {
            let after = &tokens[index + 1..];
            index += 1 + match token {
                TokenTree::Punct(pound) if pound.as_char() == '#' => self.scan_attribute(after),
                TokenTree::Ident(name) if is_condition_name(name) => {
                    self.scan_condition(name, after)
                }
                TokenTree::Group(group) => {
                    self.scan(group.stream());
                    0
                }
                TokenTree::Ident(_) | TokenTree::Punct(_) | TokenTree::Literal(_) => 0,
            };
        }
    }

    fn scan_attribute(&mut self, after_pound: &[TokenTree]) -> usize {
        let (inner, rest) = match after_pound {
            [TokenTree::Punct(bang), rest @ ..] if bang.as_char() == '!' => (1, rest),
            rest => (0, rest),
        };
        let [TokenTree::Group(attribute), ..] = rest else {
            return 0;
        };
        if attribute.delimiter() != Delimiter::Bracket {
            return 0;
        }
        let content: Vec<TokenTree> = attribute.stream().into_iter().collect();
        match content.as_slice() {
            [TokenTree::Ident(name), ..] if is_condition_name(name) => {
                if contains_template_variable(attribute.stream()) {
                    self.report_template(name.span());
                } else if !declares_test_module(&rest[1..], attribute.stream()) {
                    let hooks = syn::parse2(attribute.stream())
                        .and_then(|attribute: Meta| attribute_hooks(&attribute));
                    self.report(name.span(), hooks);
                }
            }
            [template, TokenTree::Ident(variable), arguments, ..]
                if is_template_variable(template)
                    && variable != CRATE_VARIABLE
                    && (matches!(arguments, TokenTree::Group(_))
                        || is_template_variable(arguments)) =>
            {
                self.report_template(template.span());
            }
            _ => self.scan(attribute.stream()),
        }
        inner + 1
    }

    fn scan_condition(&mut self, name: &Ident, after: &[TokenTree]) -> usize {
        match after {
            [TokenTree::Punct(bang), TokenTree::Group(condition), ..]
                if bang.as_char() == '!'
                    && name.unraw() == CONFIGURATION
                    && condition.delimiter() != Delimiter::None =>
            {
                if contains_template_variable(condition.stream()) {
                    self.report_template(name.span());
                } else {
                    self.report(name.span(), parsed_condition_hooks(condition.stream()));
                }
                2
            }
            [TokenTree::Group(arguments), ..]
                if arguments.delimiter() == Delimiter::Parenthesis =>
            {
                if contains_template_variable(arguments.stream()) {
                    self.report_template(name.span());
                } else {
                    let condition: TokenStream = [
                        TokenTree::Ident(name.clone()),
                        TokenTree::Group(arguments.clone()),
                    ]
                    .into_iter()
                    .collect();
                    if let Ok(hooks) = syn::parse2(condition)
                        .and_then(|condition: Meta| attribute_hooks(&condition))
                    {
                        self.report(name.span(), Ok(hooks));
                    }
                }
                1
            }
            [template, ..] if is_template_variable(template) => {
                self.report_template(name.span());
                0
            }
            _ => 0,
        }
    }
}

fn parsed_condition_hooks(condition: TokenStream) -> syn::Result<Vec<TestHook>> {
    condition_hooks(&syn::parse2(condition)?)
}

fn declares_test_module(after_attribute: &[TokenTree], attribute: TokenStream) -> bool {
    syn::parse2(attribute).is_ok_and(|attribute: Meta| {
        matches!(attribute_kind(&attribute), Ok(CodeKind::Test)) && module_follows(after_attribute)
    })
}

fn module_follows(tokens: &[TokenTree]) -> bool {
    match tokens {
        [
            TokenTree::Punct(pound),
            TokenTree::Group(attribute),
            rest @ ..,
        ] if pound.as_char() == '#' && attribute.delimiter() == Delimiter::Bracket => {
            module_follows(rest)
        }
        [
            TokenTree::Ident(visibility),
            TokenTree::Group(scope),
            rest @ ..,
        ] if visibility == "pub" && scope.delimiter() == Delimiter::Parenthesis => {
            module_follows(rest)
        }
        [TokenTree::Ident(visibility), rest @ ..] if visibility == "pub" => module_follows(rest),
        [TokenTree::Ident(keyword), ..] => keyword == MODULE_KEYWORD,
        _ => false,
    }
}

impl<'ast> Visit<'ast> for TestConditions {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        match code_kind(&module.attrs) {
            Ok(CodeKind::Test) => {}
            Ok(CodeKind::Production) => visit::visit_item_mod(self, module),
            Err(error) => self.report(module.ident.span(), Err(error)),
        }
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        self.report(attribute.pound_token.span, attribute_hooks(&attribute.meta));
        visit::visit_attribute(self, attribute);
    }

    fn visit_macro(&mut self, invocation: &'ast Macro) {
        if invokes_configuration_macro(&invocation.path) {
            let hooks = parsed_condition_hooks(invocation.tokens.clone());
            self.report(invocation.path.span(), hooks);
        }
        self.scan(invocation.tokens.clone());
        visit::visit_macro(self, invocation);
    }
}
