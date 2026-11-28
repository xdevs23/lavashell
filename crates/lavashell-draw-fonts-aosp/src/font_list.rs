// SPDX-License-Identifier: GPL-3.0-only
use lavashell_draw_fonts::{
    AxisSetting, AxisTag, FaceFile, FaceWeight, FamilyFaces, FontSource, QueryFailure, Slope,
};
use roxmltree::{Document, Node};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const SYSTEM_FONT_LISTS: [&str; 2] = ["/system/etc/font_fallback.xml", "/system/etc/fonts.xml"];
const SYSTEM_FONT_DIRECTORY: &str = "/system/fonts";

pub(crate) struct FontList {
    candidates: Vec<PathBuf>,
    font_directory: PathBuf,
    table: OnceLock<Result<FontTable, QueryFailure>>,
}

#[derive(Default)]
struct FontTable {
    families: Vec<ListedFamily>,
    aliases: Vec<Alias>,
}

struct ListedFamily {
    name: Option<String>,
    languages: Vec<String>,
    faces: Vec<Result<FaceFile, QueryFailure>>,
}

struct Alias {
    name: String,
    to: String,
    weight: Option<FaceWeight>,
}

impl FontList {
    pub fn system() -> Self {
        Self::reading(
            SYSTEM_FONT_LISTS.map(PathBuf::from).to_vec(),
            SYSTEM_FONT_DIRECTORY.into(),
        )
    }

    fn reading(candidates: Vec<PathBuf>, font_directory: PathBuf) -> Self {
        Self {
            candidates,
            font_directory,
            table: OnceLock::new(),
        }
    }

    fn table(&self) -> Result<&FontTable, QueryFailure> {
        (self.table.get_or_init(|| self.read_newest()).as_ref()).map_err(Clone::clone)
    }

    fn read_newest(&self) -> Result<FontTable, QueryFailure> {
        for path in &self.candidates {
            match std::fs::read_to_string(path) {
                Ok(text) => return FontTable::parse(path, &text, &self.font_directory),
                Err(missing) if missing.kind() == ErrorKind::NotFound => {}
                Err(source) => {
                    return Err(QueryFailure::ReadCatalog {
                        path: path.clone(),
                        source: Arc::new(source),
                    });
                }
            }
        }
        Ok(FontTable::default())
    }
}

impl FontSource for FontList {
    fn family_faces(&self, family: &str) -> Result<Vec<FamilyFaces>, QueryFailure> {
        let table = self.table()?;
        let alias = table.aliases.iter().find(|alias| alias.name == family);
        let target = alias.map_or(family, |alias| alias.to.as_str());
        let Some(listed) =
            (table.families.iter()).find(|listed| listed.name.as_deref() == Some(target))
        else {
            return Ok(Vec::new());
        };
        let mut faces = FamilyFaces {
            weight: alias.and_then(|alias| alias.weight),
            ..FamilyFaces::default()
        };
        for face in &listed.faces {
            match face {
                Ok(file) if !faces.files.contains(file) => faces.files.push(file.clone()),
                Ok(_) => {}
                Err(unusable) => faces.unusable.push(unusable.clone()),
            }
        }
        Ok(vec![faces])
    }

    fn fallback_faces(
        &self,
        _: char,
        language: Option<&str>,
    ) -> Result<Vec<FaceFile>, QueryFailure> {
        Ok((self.table()?.families.iter())
            .filter(|listed| listed.name.is_none())
            .filter(|listed| language.is_none_or(|language| listed.speaks(language)))
            .flat_map(|listed| listed.faces.iter().filter_map(|face| face.as_ref().ok()))
            .cloned()
            .collect())
    }
}

impl FontTable {
    fn parse(path: &Path, text: &str, font_directory: &Path) -> Result<Self, QueryFailure> {
        let document = Document::parse(text).map_err(|error| {
            let position = error.pos();
            QueryFailure::MalformedCatalog {
                path: path.to_owned(),
                row: position.row,
                column: position.col,
            }
        })?;
        let mut table = Self::default();
        for entry in document.root_element().children() {
            if entry.has_tag_name("family") || entry.has_tag_name("family-list") {
                table.families.push(ListedFamily {
                    name: entry.attribute("name").map(str::to_owned),
                    languages: (entry.attribute("lang").into_iter())
                        .flat_map(str::split_whitespace)
                        .map(str::to_owned)
                        .collect(),
                    faces: (entry.descendants())
                        .filter(|node| node.has_tag_name("font"))
                        .map(|font| face_file(&document, font, path, font_directory))
                        .collect(),
                });
            } else if let (true, Some(name), Some(to)) = (
                entry.has_tag_name("alias"),
                entry.attribute("name"),
                entry.attribute("to"),
            ) {
                table.aliases.push(Alias {
                    name: name.to_owned(),
                    to: to.to_owned(),
                    weight: (entry
                        .attribute("weight")
                        .and_then(|weight| weight.parse().ok()))
                    .map(FaceWeight::new),
                });
            }
        }
        Ok(table)
    }
}

impl ListedFamily {
    fn speaks(&self, language: &str) -> bool {
        self.languages.iter().any(|tag| {
            tag.strip_prefix(language)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
        })
    }
}

fn face_file(
    document: &Document<'_>,
    font: Node<'_, '_>,
    path: &Path,
    font_directory: &Path,
) -> Result<FaceFile, QueryFailure> {
    let malformed = || {
        let position = document.text_pos_at(font.range().start);
        QueryFailure::MalformedEntry {
            path: path.to_owned(),
            row: position.row,
            column: position.col,
        }
    };
    let index =
        (font.attribute("index").map_or(Ok(0), str::parse)).map_err(|_not_a_number| malformed())?;
    let settings = (font.children())
        .filter(|node| node.has_tag_name("axis"))
        .map(|axis| {
            Some(AxisSetting {
                axis: AxisTag(axis.attribute("tag")?.as_bytes().try_into().ok()?),
                value: axis.attribute("stylevalue")?.parse().ok()?,
            })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or_else(malformed)?;
    let slope = (font.attribute("style"))
        .map(|style| listed_slope(style).ok_or_else(malformed))
        .transpose()?;
    let name: String = (font.children())
        .filter(Node::is_text)
        .filter_map(|text| text.text())
        .collect();
    let name = Some(name.trim())
        .filter(|name| !name.is_empty())
        .ok_or_else(malformed)?;
    Ok(FaceFile {
        settings,
        slope,
        ..FaceFile::new(font_directory.join(name), index)
    })
}

fn listed_slope(style: &str) -> Option<Slope> {
    match style {
        "normal" => Some(Slope::Upright),
        "italic" => Some(Slope::Italic),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
