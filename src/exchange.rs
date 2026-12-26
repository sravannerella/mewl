use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, time::Duration};
use ureq::{
    tls::{RootCerts, TlsConfig},
    Agent,
};

const GRAPH_URL: &str = "https://anypoint.mulesoft.com/graph/api/v1/graphql";
const QUERY: &str = r#"
query MewlConnectorSearch($term: String, $limit: Int!, $offset: Int!) {
  assets(query: {
    searchTerm: $term, limit: $limit, offset: $offset, types: ["extension"],
    noTags: [{key: "generated", value: "true"}]
  }, latestVersionsOnly: true) {
    name description groupId assetId version status isSnapshot
    files { classifier packaging }
    tags { key value }
  }
}
"#;

#[derive(Deserialize)]
struct Response {
    data: Option<SearchData>,
    #[serde(default)]
    errors: Vec<GraphError>,
}

#[derive(Deserialize)]
struct GraphError {
    message: String,
}

#[derive(Deserialize)]
struct SearchData {
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Asset {
    name: String,
    description: Option<String>,
    group_id: String,
    asset_id: String,
    version: String,
    status: String,
    is_snapshot: bool,
    files: Vec<ExchangeFile>,
    tags: Option<Vec<Tag>>,
}

#[derive(Deserialize)]
struct ExchangeFile {
    classifier: Option<String>,
    packaging: Option<String>,
}

#[derive(Deserialize)]
struct Tag {
    key: Option<String>,
    value: String,
}

#[derive(Serialize)]
struct Connector {
    name: String,
    description: Option<String>,
    group_id: String,
    asset_id: String,
    version: String,
    coordinate: String,
    minimum_mule_version: Option<String>,
    status: String,
    exchange_url: String,
}

fn plain(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|character| !character.is_control())
        .collect()
}

impl Asset {
    fn into_connector(self) -> Option<Connector> {
        let path_part =
            |part: &str| super::pinned_coordinate_part(part) && !matches!(part, "." | "..");
        if self.is_snapshot
            || !matches!(self.status.as_str(), "published" | "deprecated")
            || ![&self.group_id, &self.asset_id, &self.version]
                .iter()
                .all(|part| path_part(part))
            || !super::pinned_version(&self.version)
            || !self.files.iter().any(|file| {
                file.classifier.as_deref() == Some("mule-plugin")
                    && file.packaging.as_deref() == Some("jar")
            })
        {
            return None;
        }
        let minimum_mule_version = self
            .tags
            .into_iter()
            .flatten()
            .find(|tag| {
                tag.key.as_deref() == Some("min-mule-version") && super::pinned_version(&tag.value)
            })
            .map(|tag| tag.value);
        Some(Connector {
            name: plain(&self.name),
            description: self
                .description
                .as_deref()
                .map(plain)
                .filter(|description| !description.is_empty()),
            coordinate: format!("{}:{}:{}", self.group_id, self.asset_id, self.version),
            exchange_url: format!(
                "https://anypoint.mulesoft.com/exchange/{}/{}/{}/",
                self.group_id, self.asset_id, self.version
            ),
            group_id: self.group_id,
            asset_id: self.asset_id,
            version: self.version,
            status: self.status,
            minimum_mule_version,
        })
    }
}

fn response_assets(response: Response, status: u16) -> Result<Vec<Asset>> {
    if let Some(error) = response.errors.first() {
        bail!(
            "Exchange rejected the search (HTTP {status}): {}",
            plain(&error.message)
        );
    }
    ensure!(
        (200..300).contains(&status),
        "Exchange search returned HTTP {status}"
    );
    Ok(response
        .data
        .context("Exchange search returned no asset data")?
        .assets)
}

pub(super) fn search(query: &str, limit: u32, offset: i32, json: bool) -> Result<()> {
    let query = query.trim();
    let term = (!query.is_empty()).then_some(query);
    let agent = Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .max_redirects(0)
        .http_status_as_error(false)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .new_agent();
    let mut response = agent
        .post(GRAPH_URL)
        .header("Accept", "application/json")
        .send_json(serde_json::json!({
            "query": QUERY,
            "variables": { "term": term, "limit": limit, "offset": offset }
        }))
        .context("Could not reach Anypoint Exchange")?;
    let status = response.status().as_u16();
    let payload = response
        .body_mut()
        .with_config()
        .limit(2 * 1024 * 1024)
        .read_json()
        .with_context(|| format!("Invalid Exchange search response (HTTP {status})"))?;
    let assets = response_assets(payload, status)?;
    let full_page = assets.len() >= limit as usize;
    let mut seen = BTreeSet::new();
    let connectors = assets
        .into_iter()
        .filter_map(Asset::into_connector)
        .filter(|connector| seen.insert(connector.coordinate.clone()))
        .collect::<Vec<_>>();

    if json {
        println!("{}", serde_json::to_string_pretty(&connectors)?);
    } else {
        for connector in &connectors {
            let status = if connector.status == "deprecated" {
                " (deprecated)"
            } else {
                ""
            };
            println!("{}{}\n  {}", connector.name, status, connector.coordinate);
            if let Some(version) = &connector.minimum_mule_version {
                println!("  Mule {version} or newer");
            }
            if let Some(description) = &connector.description {
                println!("  {description}");
            }
            println!("  {}\n", connector.exchange_url);
        }
        if connectors.is_empty() {
            println!("No matching Mule 4 connectors or modules on this Exchange page.");
        }
        if full_page {
            if let Some(next) = offset.checked_add(limit as i32) {
                println!("Next Exchange page: rerun with --offset {next}");
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_only_released_mule_plugin_assets_to_pinned_coordinates() {
        let plugin = serde_json::json!({
            "name": "Amazon S3 Connector - Mule 4", "description": null,
            "groupId": "com.mulesoft.connectors", "assetId": "mule-amazon-s3-connector",
            "version": "8.0.11", "status": "published", "isSnapshot": false,
            "files": [{"classifier": "mule-plugin", "packaging": "jar"}],
            "tags": [{"key": "min-mule-version", "value": "4.9.0"}]
        });
        let mut docs = plugin.clone();
        docs["files"][0]["classifier"] = "docs".into();
        let mut snapshot = plugin.clone();
        snapshot["isSnapshot"] = true.into();
        let payload = serde_json::from_value(
            serde_json::json!({"data": {"assets": [plugin, docs, snapshot]}}),
        )
        .unwrap();
        let results = response_assets(payload, 200)
            .unwrap()
            .into_iter()
            .filter_map(Asset::into_connector)
            .collect::<Vec<_>>();
        assert_eq!(results.len(), 1);
        assert_eq!(
            results[0].coordinate,
            "com.mulesoft.connectors:mule-amazon-s3-connector:8.0.11"
        );
        assert_eq!(results[0].minimum_mule_version.as_deref(), Some("4.9.0"));
        assert!(results[0]
            .exchange_url
            .ends_with("/mule-amazon-s3-connector/8.0.11/"));
    }

    #[test]
    fn distinguishes_empty_results_from_graph_errors() {
        let empty = serde_json::from_str(r#"{"data":{"assets":[]}}"#).unwrap();
        assert!(response_assets(empty, 200).unwrap().is_empty());
        let error =
            serde_json::from_str(r#"{"errors":[{"message":"Service unavailable"}],"data":null}"#)
                .unwrap();
        assert!(response_assets(error, 200)
            .err()
            .unwrap()
            .to_string()
            .contains("Service unavailable"));
    }
}
