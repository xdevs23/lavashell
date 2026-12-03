// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod collection;
mod files;

pub use collection::{Collection, PackageFeatures};
pub use files::{FACTS_EXTENSION, FactsError, read_crate_facts, write_crate_facts};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ItemKey(pub String);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SourceFile {
    Workspace(PathBuf),
    BuildOutput { package: String, path: PathBuf },
    OutsideWorkspace(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SourceLocation {
    pub file: SourceFile,
    pub line: usize,
    pub column: usize,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct CrateFacts {
    pub package: String,
    pub crate_name: String,
    pub bodies: Vec<Body>,
    pub trait_impls: Vec<TraitImpl>,
    pub traits: Vec<ItemKey>,
    pub types: Vec<TypeFacts>,
    pub entry_points: Vec<ItemKey>,
    pub macros: Vec<MacroFacts>,
    pub public_api: Option<PublicApi>,
    pub features: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BodyKind {
    Function,
    Closure,
    Constant,
    UnnamedConstant,
    ConstantExpression,
    Static,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodeOrigin {
    Written,
    Derived,
    ForeignMacro,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Body {
    pub key: ItemKey,
    pub kind: BodyKind,
    pub origin: CodeOrigin,
    pub name: String,
    pub location: Option<SourceLocation>,
    pub evaluated_with: Option<ItemKey>,
    pub uses: Uses,
    pub variant_reads: Vec<VariantRead>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Uses {
    pub items: Vec<ItemKey>,
    pub compile_time_items: Vec<ItemKey>,
    pub trait_items: Vec<ItemKey>,
    pub virtual_calls: Vec<ItemKey>,
    pub vtable_entries: Vec<VtableEntry>,
    pub types: Vec<ItemKey>,
    pub variants: Vec<ItemKey>,
    pub const_evaluation: ConstEvaluationUses,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct ConstEvaluationUses {
    pub items: Vec<ItemKey>,
    pub trait_items: Vec<ItemKey>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct VtableEntry {
    pub trait_key: ItemKey,
    pub trait_item: ItemKey,
    pub implementation: ItemKey,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct VariantRead {
    pub variant: ItemKey,
    pub location: SourceLocation,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TraitImpl {
    pub trait_key: ItemKey,
    pub self_type: Option<ItemKey>,
    pub header_definitions: Vec<ItemKey>,
    pub items: Vec<ImplItem>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct ImplItem {
    pub item: ItemKey,
    pub trait_item: ItemKey,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct TypeFacts {
    pub key: ItemKey,
    pub origin: CodeOrigin,
    pub field_types: Vec<ItemKey>,
    pub destructor: Option<ItemKey>,
    pub variants: Vec<VariantFacts>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct VariantFacts {
    pub key: ItemKey,
    pub name: String,
    pub location: Option<SourceLocation>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MacroFacts {
    pub key: ItemKey,
    pub uses: Uses,
    pub macros: Vec<ItemKey>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct PublicApi {
    pub items: Vec<ItemKey>,
    pub nameable_types: Vec<ItemKey>,
    pub obtainable_types: Vec<ItemKey>,
    pub traits: Vec<ItemKey>,
    pub macros: Vec<ItemKey>,
}
