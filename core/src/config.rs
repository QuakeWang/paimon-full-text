// Licensed to the Apache Software Foundation (ASF) under one
// or more contributor license agreements.  See the NOTICE file
// distributed with this work for additional information
// regarding copyright ownership.  The ASF licenses this file
// to you under the Apache License, Version 2.0 (the
// "License"); you may not use this file except in compliance
// with the License.  You may obtain a copy of the License at
//
//   http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing,
// software distributed under the License is distributed on an
// "AS IS" BASIS, WITHOUT WARRANTIES OR CONDITIONS OF ANY
// KIND, either express or implied.  See the License for the
// specific language governing permissions and limitations
// under the License.

use crate::build::IndexBuildConfig;
use crate::tokenizer::TokenizerConfig;
use crate::{FtIndexError, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FullTextIndexConfig {
    #[serde(default = "default_row_id_field")]
    pub row_id_field: String,
    #[serde(default = "default_text_fields")]
    pub text_fields: Vec<String>,
    #[serde(default)]
    pub tokenizer: TokenizerConfig,
    /// Writer resources. Serde omits this field, so readers see the default settings.
    #[serde(skip)]
    pub build: IndexBuildConfig,
}

impl Default for FullTextIndexConfig {
    fn default() -> Self {
        Self {
            row_id_field: default_row_id_field(),
            text_fields: default_text_fields(),
            tokenizer: TokenizerConfig::default(),
            build: IndexBuildConfig::default(),
        }
    }
}

fn default_row_id_field() -> String {
    "row_id".to_string()
}

fn default_text_fields() -> Vec<String> {
    vec!["text".to_string()]
}

impl FullTextIndexConfig {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses index options. Aliases of the same option must agree after parsing.
    pub fn from_options(options: &HashMap<String, String>) -> Result<Self> {
        let tokenizer = TokenizerConfig::from_options(options)?;
        let build = IndexBuildConfig::from_options(options)?;
        let mut row_id_field = None;
        let mut text_field = None;
        let mut text_fields = None;
        for (raw_key, value) in options {
            let key = normalize_option_key(raw_key);
            match key.as_str() {
                "row-id-field" => set_option(&mut row_id_field, &key, clean_name(value, &key)?)?,
                "text-field" => set_option(&mut text_field, &key, clean_name(value, &key)?)?,
                "text-fields" | "columns" => {
                    set_option(&mut text_fields, "text-fields", split_text_fields(value)?)?
                }
                _ => {}
            }
        }

        let mut fields = text_fields
            .or_else(|| text_field.clone().map(|field| vec![field]))
            .unwrap_or_else(default_text_fields);
        dedup_preserve_order(&mut fields);
        if fields.is_empty() {
            return invalid("text-fields", "must contain at least one field");
        }

        let config = Self {
            row_id_field: row_id_field.unwrap_or_else(default_row_id_field),
            text_fields: fields,
            tokenizer,
            build,
        };
        config.validate()?;
        Ok(config)
    }

    pub fn tokenizer(mut self, tokenizer: TokenizerConfig) -> Self {
        self.tokenizer = tokenizer;
        self
    }

    pub fn with_text_fields<I, S>(mut self, fields: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.text_fields = fields.into_iter().map(Into::into).collect();
        self
    }

    /// Sets the indexing threads and their shared memory budget for this writer.
    ///
    /// ```
    /// use paimon_ftindex_core::{FullTextIndexConfig, FullTextIndexWriter, IndexBuildConfig};
    ///
    /// let config = FullTextIndexConfig::new().with_build(IndexBuildConfig {
    ///     writer_threads: 2,
    ///     writer_memory_bytes: 64 << 20,
    /// });
    /// let mut writer = FullTextIndexWriter::new(config)?;
    /// writer.add_document(1, "Apache Paimon")?;
    /// # Ok::<(), paimon_ftindex_core::FtIndexError>(())
    /// ```
    pub fn with_build(mut self, build: IndexBuildConfig) -> Self {
        self.build = build;
        self
    }

    pub fn with_positions(mut self, with_positions: bool) -> Self {
        self.tokenizer.with_position = with_positions;
        self
    }

    pub fn indexed_text_fields(&self) -> Vec<&str> {
        let fields = self.text_fields.iter().map(String::as_str).collect();
        dedup_strs(fields)
    }

    pub fn default_text_field(&self) -> &str {
        self.text_fields
            .first()
            .map(String::as_str)
            .unwrap_or("text")
    }

    pub fn validate(&self) -> Result<()> {
        if self.row_id_field.trim().is_empty() {
            return invalid("row-id-field", "must not be empty");
        }
        let mut fields = self.text_fields.clone();
        dedup_preserve_order(&mut fields);
        if fields.is_empty() {
            return invalid("text-fields", "must contain at least one field");
        }
        for field in fields {
            if field.trim().is_empty() {
                return invalid("text-fields", "must not contain empty field names");
            }
            if field == self.row_id_field {
                return invalid("text-fields", "must not contain the row id field");
            }
        }
        self.build.validate()?;
        self.tokenizer.validate()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FullTextIndexMetadata {
    #[serde(default)]
    pub config: FullTextIndexConfig,
    #[serde(default)]
    pub document_count: u64,
    #[serde(default)]
    pub tantivy_version: String,
}

pub(crate) fn normalize_option_key(raw_key: &str) -> String {
    raw_key
        .strip_prefix("fulltext.")
        .or_else(|| raw_key.strip_prefix("tantivy."))
        .unwrap_or(raw_key)
        .trim()
        .to_lowercase()
        .replace('_', "-")
}

fn set_option<T: PartialEq>(slot: &mut Option<T>, key: &str, parsed: T) -> Result<()> {
    if slot.as_ref().is_some_and(|old| old != &parsed) {
        return invalid(key, "conflicting values for aliases of the same option");
    }
    *slot = Some(parsed);
    Ok(())
}

fn clean_name(value: &str, key: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        invalid(key, "must not be empty")
    } else {
        Ok(value.to_string())
    }
}

fn split_text_fields(value: &str) -> Result<Vec<String>> {
    let mut fields = value
        .split([',', ';'])
        .map(str::trim)
        .filter(|field| !field.is_empty())
        .map(ToOwned::to_owned)
        .collect::<Vec<_>>();
    dedup_preserve_order(&mut fields);
    if fields.is_empty() {
        invalid("text-fields", "must contain at least one field")
    } else {
        Ok(fields)
    }
}

fn dedup_preserve_order(fields: &mut Vec<String>) {
    let mut deduped = Vec::with_capacity(fields.len());
    for field in fields.drain(..) {
        if !deduped.contains(&field) {
            deduped.push(field);
        }
    }
    *fields = deduped;
}

fn dedup_strs(fields: Vec<&str>) -> Vec<&str> {
    let mut deduped = Vec::with_capacity(fields.len());
    for field in fields {
        if !deduped.contains(&field) {
            deduped.push(field);
        }
    }
    deduped
}

fn invalid<T>(key: &str, message: &str) -> Result<T> {
    Err(FtIndexError::InvalidOption {
        key: key.to_string(),
        message: message.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(pairs: &[(&str, &str)]) -> Result<FullTextIndexConfig> {
        let options = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        FullTextIndexConfig::from_options(&options)
    }

    #[test]
    fn accepts_equivalent_field_aliases() {
        let config = parse(&[
            ("row-id-field", " id "),
            ("fulltext.ROW_ID_FIELD", "id"),
            ("text-field", " body "),
            ("tantivy.Text_Field", "body"),
        ])
        .unwrap();
        assert_eq!(config.row_id_field, "id");
        assert_eq!(config.text_fields, ["body"]);

        let config = parse(&[
            ("fulltext.TEXT_FIELDS", "title;body"),
            ("tantivy.columns", " title, body, title "),
        ])
        .unwrap();
        assert_eq!(config.text_fields, ["title", "body"]);
    }

    #[test]
    fn rejects_conflicting_field_aliases() {
        fn assert_conflict(expected_key: &str, pairs: &[(&str, &str)]) {
            for _ in 0..32 {
                let err = parse(pairs).unwrap_err();
                assert!(matches!(
                    err,
                    FtIndexError::InvalidOption { key, message }
                        if key == expected_key && message.contains("conflict")
                ));
            }
        }

        assert_conflict(
            "row-id-field",
            &[("row-id-field", "id"), ("fulltext.row_id_field", "ID")],
        );
        assert_conflict(
            "text-field",
            &[("text-field", "body"), ("tantivy.text_field", "title")],
        );
        assert_conflict(
            "text-fields",
            &[("text-fields", "body"), ("columns", "title")],
        );
        assert_conflict(
            "text-fields",
            &[("text-fields", "title,body"), ("columns", "body,title")],
        );
        assert_conflict(
            "text-field",
            &[
                ("text-field", "body"),
                ("fulltext.text-field", "title"),
                ("text-fields", "title,body"),
            ],
        );
    }

    #[test]
    fn text_fields_take_precedence_over_text_field() {
        for key in ["text-fields", "columns"] {
            for _ in 0..32 {
                let config = parse(&[("text-field", "body"), (key, "title,body")]).unwrap();
                assert_eq!(config.text_fields, ["title", "body"]);
                assert_eq!(config.default_text_field(), "title");
            }
        }
    }

    #[test]
    fn rejects_invalid_field_names() {
        for (key, value) in [
            ("row-id-field", " "),
            ("text-field", ""),
            ("text-fields", " , ; "),
            ("text-fields", "body,row_id"),
        ] {
            let err = parse(&[(key, value)]).unwrap_err();
            assert!(matches!(err, FtIndexError::InvalidOption { key: k, .. } if k == key));
        }
    }
}
