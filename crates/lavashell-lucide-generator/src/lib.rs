// SPDX-License-Identifier: GPL-3.0-only
#![forbid(unsafe_code)]

mod code;
mod convert;
mod outline;

use std::path::{Path, PathBuf};
use std::{fs, io};

use code::quote_icons;
use convert::convert;
use lavashell_build_script::constant_identifier;
use outline::Converted;
use proc_macro2::{Ident, TokenStream};
use thiserror::Error;

pub use convert::ConvertError;

#[derive(Debug, Error)]
pub enum GenerateError {
    #[error("cannot list the icons in {}", .directory.display())]
    ListIcons {
        directory: PathBuf,
        source: io::Error,
    },
    #[error("the icon {} does not have a name in UTF-8", .file.display())]
    IconName { file: PathBuf },
    #[error("the name of the icon {} does not make a valid identifier in the code", .file.display())]
    IconIdentifier { file: PathBuf },
    #[error("cannot read the icon {}", .file.display())]
    ReadIcon { file: PathBuf, source: io::Error },
    #[error("cannot convert the icon {}", .file.display())]
    ConvertIcon { file: PathBuf, source: ConvertError },
}

pub fn icons_code(directory: &Path) -> Result<TokenStream, GenerateError> {
    let icons = (svg_files(directory)?.iter())
        .map(|file| named_icon(file))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(quote_icons(&icons))
}

fn svg_files(directory: &Path) -> Result<Vec<PathBuf>, GenerateError> {
    let list = |source| GenerateError::ListIcons {
        directory: directory.to_path_buf(),
        source,
    };
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).map_err(list)? {
        let path = entry.map_err(list)?.path();
        if path.extension().is_some_and(|extension| extension == "svg") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn named_icon(file: &Path) -> Result<(Ident, Converted), GenerateError> {
    let stem = (file.file_stem().and_then(|stem| stem.to_str())).ok_or_else(|| {
        GenerateError::IconName {
            file: file.to_path_buf(),
        }
    })?;
    let name = constant_identifier(stem).ok_or_else(|| GenerateError::IconIdentifier {
        file: file.to_path_buf(),
    })?;
    let svg = fs::read_to_string(file).map_err(|source| GenerateError::ReadIcon {
        file: file.to_path_buf(),
        source,
    })?;
    let icon = convert(&svg).map_err(|source| GenerateError::ConvertIcon {
        file: file.to_path_buf(),
        source,
    })?;
    Ok((name, icon))
}

#[cfg(test)]
mod tests;
