// SPDX-License-Identifier: GPL-3.0-only
use crate::{Collection, CrateFacts};
use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};

pub const FACTS_EXTENSION: &str = "json";

#[derive(Debug, thiserror::Error)]
pub enum FactsError {
    #[error("the facts file {path} cannot be created")]
    Create {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the facts file {path} cannot be written")]
    Write {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("the facts file {path} cannot be flushed")]
    Flush {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the facts directory {path} cannot be listed")]
    List {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the facts file {path} cannot be opened")]
    Open {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("the facts file {path} cannot be read")]
    Read {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
}

pub fn write_crate_facts(
    collection: &Collection,
    unit: &str,
    facts: &CrateFacts,
) -> Result<(), FactsError> {
    let path = collection
        .facts_directory
        .join(unit)
        .with_extension(FACTS_EXTENSION);
    let file = File::create(&path).map_err(|source| FactsError::Create {
        path: path.clone(),
        source,
    })?;
    let mut writer = BufWriter::new(file);
    serde_json::to_writer(&mut writer, facts).map_err(|source| FactsError::Write {
        path: path.clone(),
        source,
    })?;
    writer
        .flush()
        .map_err(|source| FactsError::Flush { path, source })
}

pub fn read_crate_facts(directory: &Path) -> Result<Vec<CrateFacts>, FactsError> {
    let listed = |source| FactsError::List {
        path: directory.to_owned(),
        source,
    };
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(listed)? {
        let path = entry.map_err(listed)?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == FACTS_EXTENSION)
        {
            paths.push(path);
        }
    }
    paths.sort();
    paths.iter().map(|path| read_facts_file(path)).collect()
}

fn read_facts_file(path: &Path) -> Result<CrateFacts, FactsError> {
    let file = File::open(path).map_err(|source| FactsError::Open {
        path: path.to_owned(),
        source,
    })?;
    serde_json::from_reader(BufReader::new(file)).map_err(|source| FactsError::Read {
        path: path.to_owned(),
        source,
    })
}
