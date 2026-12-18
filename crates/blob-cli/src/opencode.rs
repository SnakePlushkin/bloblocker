use blob_ipc::{Error, Result};
use jsonc_parser::{
    ParseOptions,
    cst::{CstInputValue, CstRootNode},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Format {
    V1,
    V2,
}

pub fn config_dir() -> Result<PathBuf> {
    let home = directories::BaseDirs::new()
        .ok_or_else(Error::internal)?
        .home_dir()
        .to_owned();
    Ok(std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("opencode"))
}

fn options() -> ParseOptions {
    ParseOptions {
        allow_comments: true,
        allow_trailing_commas: true,
        allow_loose_object_property_names: false,
        allow_missing_commas: false,
        allow_single_quoted_strings: false,
        allow_hexadecimal_numbers: false,
        allow_unary_plus_numbers: false,
        allow_bare_decimal_point_numbers: false,
        allow_non_finite_numbers: false,
        allow_extended_string_escapes: false,
    }
}

fn parse(text: &str) -> Result<Value> {
    let tree = CstRootNode::parse(text, &options())
        .map_err(|_| Error::invalid("Cannot parse existing OpenCode JSON/JSONC config"))?;
    if tree.value().is_none() {
        return Ok(json!({}));
    }
    // JSON parsers differ on duplicate keys; never edit a different entry from
    // the one OpenCode will read. Only these containers are modified below.
    if let Some(root) = tree.object_value() {
        let mcp = root.object_value("mcp");
        let servers = mcp.as_ref().and_then(|m| m.object_value("servers"));
        for object in [Some(root), mcp, servers].into_iter().flatten() {
            let mut names = std::collections::HashSet::new();
            for property in object.properties() {
                if !names.insert(property.decoded_name()) {
                    return Err(Error::invalid(
                        "Duplicate keys in OpenCode configuration; resolve them before connecting",
                    ));
                }
            }
        }
    }
    let value: Value = jsonc_parser::parse_to_serde_value(text, &options())
        .map_err(|_| Error::invalid("Cannot parse existing OpenCode JSON/JSONC config"))?;
    if !value.is_object() {
        return Err(Error::invalid("OpenCode config must be an object"));
    }
    Ok(value)
}

fn existing_format(config: &Value) -> Result<Option<Format>> {
    let Some(mcp) = config.get("mcp") else {
        return Ok(None);
    };
    let mcp = mcp
        .as_object()
        .ok_or_else(|| Error::invalid("OpenCode mcp must be an object"))?;
    let v1 = mcp
        .values()
        .any(|v| v.get("type").is_some() || v.get("enabled").is_some());
    let v2 = mcp.contains_key("servers") || mcp.contains_key("timeout");
    if v1 && v2 {
        return Err(Error::invalid(
            "Mixed OpenCode MCP layouts; migrate the config with OpenCode first",
        ));
    }
    if v2 && mcp.get("servers").is_some_and(|v| !v.is_object()) {
        return Err(Error::invalid("OpenCode mcp.servers must be an object"));
    }
    Ok(if v2 {
        Some(Format::V2)
    } else if v1 {
        Some(Format::V1)
    } else {
        None
    })
}

async fn installed_format() -> Result<Format> {
    let mut command = tokio::process::Command::new("opencode");
    command
        .arg("--version")
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    let result = tokio::time::timeout(Duration::from_secs(3), command.output()).await;
    match result {
        Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(Format::V2),
        Ok(Ok(output)) if output.status.success() => {
            match String::from_utf8_lossy(&output.stdout)
                .trim()
                .trim_start_matches('v')
                .split('.')
                .next()
            {
                Some("1") => Ok(Format::V1),
                Some("2") => Ok(Format::V2),
                _ => Err(Error::invalid(
                    "Cannot detect OpenCode version; use --opencode-format v1 or v2",
                )),
            }
        }
        _ => Err(Error::invalid(
            "Cannot detect OpenCode version; use --opencode-format v1 or v2",
        )),
    }
}

pub struct Config {
    pub path: PathBuf,
    old: String,
    format: Format,
}
impl Config {
    pub async fn load(path: Option<&Path>, format: Option<Format>) -> Result<Self> {
        let path = if let Some(path) = path {
            path.to_owned()
        } else if let Some(path) = std::env::var_os("OPENCODE_CONFIG") {
            PathBuf::from(path)
        } else {
            let dir = config_dir()?;
            if dir.join("opencode.jsonc").exists() {
                dir.join("opencode.jsonc")
            } else {
                dir.join("opencode.json")
            }
        };
        let old = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => return Err(Error::invalid("Cannot read existing OpenCode config")),
        };
        let existing = existing_format(&parse(&old)?)?;
        if format.is_some() && existing.is_some() && format != existing {
            return Err(Error::invalid(
                "OpenCode format differs from existing MCP entries; migrate the config first",
            ));
        }
        let format = match format.or(existing) {
            Some(f) => f,
            None => installed_format().await?,
        };
        Ok(Self { path, old, format })
    }
    pub fn write(self, executable: &Path, environment: Value) -> Result<Value> {
        let updated = render(&self.old, self.format, executable, environment)?;
        let Some(updated) = updated else {
            return Ok(
                json!({"client":"opencode","configured":true,"changed":false,"path":self.path}),
            );
        };
        let backup = crate::connect::backup(&self.path)?;
        lockerd::config::private_write(&self.path, updated.as_bytes())?;
        Ok(
            json!({"client":"opencode","configured":true,"changed":true,"path":self.path,"backup":backup}),
        )
    }
}

fn input(value: Value) -> CstInputValue {
    match value {
        Value::Null => CstInputValue::Null,
        Value::Bool(v) => CstInputValue::Bool(v),
        Value::Number(v) => CstInputValue::Number(v.to_string()),
        Value::String(v) => CstInputValue::String(v),
        Value::Array(v) => CstInputValue::Array(v.into_iter().map(input).collect()),
        Value::Object(v) => {
            CstInputValue::Object(v.into_iter().map(|(k, v)| (k, input(v))).collect())
        }
    }
}

fn render(
    old: &str,
    format: Format,
    executable: &Path,
    environment: Value,
) -> Result<Option<String>> {
    let config = parse(old)?;
    existing_format(&config)?;
    let mut server =
        json!({"type":"local","command":[executable,"mcp"],"environment":environment,"cwd":"."});
    let previous = if format == Format::V1 {
        server["enabled"] = json!(true);
        &config["mcp"]["blob"]
    } else {
        server["pool"] = json!(false);
        server["protocol"] = json!("legacy");
        &config["mcp"]["servers"]["blob"]
    };
    if previous == &server {
        return Ok(None);
    }
    let root = CstRootNode::parse(old, &options())
        .map_err(|_| Error::invalid("Cannot edit OpenCode config"))?;
    let obj = root
        .object_value_or_create()
        .ok_or_else(|| Error::invalid("OpenCode config must be an object"))?;
    let mcp = obj
        .object_value_or_create("mcp")
        .ok_or_else(|| Error::invalid("OpenCode mcp must be an object"))?;
    let servers = if format == Format::V1 {
        mcp
    } else {
        mcp.object_value_or_create("servers")
            .ok_or_else(|| Error::invalid("OpenCode mcp.servers must be an object"))?
    };
    if let Some(property) = servers.get("blob") {
        property.set_value(input(server));
    } else {
        servers.append("blob", input(server));
    }
    Ok(Some(root.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_jsonc_and_other_servers_for_both_formats() {
        for format in [Format::V1, Format::V2] {
            let other = r#""other": {"type": "remote", "url": "https://example.org/mcp"}"#;
            let mcp = if format == Format::V1 {
                other.into()
            } else {
                format!("\"servers\": {{{other}}}, \"timeout\": {{\"startup\": 45000}}")
            };
            let old = format!(
                "{{\n  // Keep this comment\n  \"model\": \"provider/model\",\n  \"mcp\": {{{mcp}}},\n}}\n"
            );
            let env = json!({"BLOB_TOKEN":"fixture","BLOB_HOME":"/tmp/locker"});
            let updated = render(&old, format, Path::new("/tmp/blob"), env.clone())
                .unwrap()
                .unwrap();
            assert!(updated.contains("// Keep this comment"));
            let parsed = parse(&updated).unwrap();
            assert_eq!(parsed["model"], "provider/model");
            assert_eq!(existing_format(&parsed).unwrap(), Some(format));
            let servers = if format == Format::V1 {
                &parsed["mcp"]
            } else {
                &parsed["mcp"]["servers"]
            };
            assert_eq!(servers["other"]["url"], "https://example.org/mcp");
            assert_eq!(servers["blob"]["command"], json!(["/tmp/blob", "mcp"]));
            assert_eq!(servers["blob"]["environment"], env);
            assert_eq!(servers["blob"]["cwd"], ".");
            assert!(
                render(&updated, format, Path::new("/tmp/blob"), env)
                    .unwrap()
                    .is_none()
            );
        }
    }
    #[test]
    fn accepts_comment_only_config() {
        let updated = render(
            "// Configuration\n",
            Format::V2,
            Path::new("/tmp/blob"),
            json!({}),
        )
        .unwrap()
        .unwrap();
        assert!(updated.contains("// Configuration"));
        assert_eq!(
            parse(&updated).unwrap()["mcp"]["servers"]["blob"]["type"],
            "local"
        );
    }
    #[test]
    fn rejects_malformed_or_mixed_configs() {
        for text in [
            "{broken",
            "[]",
            "{\"mcp\":null}",
            "{\"mcp\":{},\"mcp\":{}}",
            "{\"mcp\":{\"blob\":{},\"blob\":{}}}",
            "{\"mcp\":{\"servers\":[]}}",
            "{\"mcp\":{\"servers\":{},\"old\":{\"type\":\"local\"}}}",
        ] {
            assert!(
                parse(text).and_then(|v| existing_format(&v)).is_err(),
                "{text}"
            );
        }
    }
}
