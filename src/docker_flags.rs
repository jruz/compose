use std::collections::BTreeMap;

use indexmap::IndexMap;

use crate::config;
use crate::env;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("docker.{section}.{flag}: use a long CLI flag name without leading dashes")]
    InvalidName { section: &'static str, flag: String },

    #[error("docker.{section}.{flag}: flag is managed by Compose")]
    Reserved { section: &'static str, flag: String },

    #[error("docker.run.label: label {label} is managed by Compose")]
    ReservedLabel { label: String },

    #[error(
        "docker.build: unknown field `build-arg`, expected `context`, `dockerfile`, `args`, or an extra build flag"
    )]
    UnknownBuildArg,

    #[error(
        "docker.{section}.{flag}: use a scalar or list; maps are only supported for docker.build.args and label"
    )]
    UnsupportedMap { section: &'static str, flag: String },
}

#[derive(Debug, serde::Deserialize)]
pub struct Build {
    pub context: String,
    pub dockerfile: Option<String>,
    #[serde(flatten)]
    pub flags: Flags,
}

pub type Flags = IndexMap<String, Value>;

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
pub enum Value {
    List(Vec<Scalar>),
    Map(IndexMap<String, Scalar>),
    Scalar(Scalar),
}

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
pub enum Scalar {
    Bool(bool),
    Number(serde_yml::Number),
    Text(String),
}

pub fn validate(docker: &config::DockerConfig) -> Result<(), Error> {
    if let Some(build) = &docker.build {
        if build.flags.contains_key("build-arg") {
            return Err(Error::UnknownBuildArg);
        }
        validate_flags("build", &build.flags, &["file", "tag", "progress", "help"])?;
    }
    validate_flags(
        "run",
        &docker.run,
        &[
            "attach",
            "detach",
            "help",
            "log-driver",
            "name",
            "net",
            "network",
            "network-alias",
            "restart",
            "rm",
            "stop-timeout",
        ],
    )
}

pub fn label_key_needs_env(flags: &Flags) -> bool {
    fn dynamic(value: &Scalar) -> bool {
        match value {
            Scalar::Text(text) => {
                let key = match text.split_once('=') {
                    Some((key, _)) => key,
                    None => text,
                };
                key.contains("${")
            }
            Scalar::Bool(_) | Scalar::Number(_) => false,
        }
    }
    match flags.get("label") {
        Some(Value::Scalar(value)) => dynamic(value),
        Some(Value::List(values)) => values.iter().any(dynamic),
        Some(Value::Map(_)) | None => false,
    }
}

pub fn validate_run_labels(flags: &Flags, env: &BTreeMap<String, String>) -> Result<(), Error> {
    if let Some(value) = flags.get("label") {
        for arg in flag_args("label", value, env) {
            let Some(label) = arg.strip_prefix("--label=") else {
                continue;
            };
            let key = match label.split_once('=') {
                Some((key, _)) => key,
                None => label,
            };
            if key == crate::docker::RUN_LABEL || key == crate::docker::CONFIG_LABEL {
                return Err(Error::ReservedLabel {
                    label: key.to_string(),
                });
            }
        }
    }
    Ok(())
}

fn validate_flags(section: &'static str, flags: &Flags, reserved: &[&str]) -> Result<(), Error> {
    for (flag, value) in flags {
        if !valid_name(flag) {
            return Err(Error::InvalidName {
                section,
                flag: flag.clone(),
            });
        }
        let flag_name = flag.as_str();
        if reserved.contains(&flag_name) {
            return Err(Error::Reserved {
                section,
                flag: flag.clone(),
            });
        }
        if matches!(value, Value::Map(_)) && !supports_map(section, flag) {
            return Err(Error::UnsupportedMap {
                section,
                flag: flag.clone(),
            });
        }
    }
    Ok(())
}

fn valid_name(flag: &str) -> bool {
    let mut chars = flag.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        && flag.len() > 1
}

fn supports_map(section: &str, flag: &str) -> bool {
    flag == "label" || (section == "build" && flag == "args")
}

pub fn build_args(build: &Build, env: &BTreeMap<String, String>) -> Vec<String> {
    let mut args: Vec<String> = build
        .flags
        .iter()
        .flat_map(|(name, value)| match name.as_str() {
            "args" => flag_args("build-arg", value, env),
            name => flag_args(name, value, env),
        })
        .collect();
    if let Some(dockerfile) = &build.dockerfile {
        let path = env::expand_vars(dockerfile, env);
        args.push(format!("--file={path}"));
    }
    args
}

pub fn args(flags: &Flags, env: &BTreeMap<String, String>) -> Vec<String> {
    flags
        .iter()
        .flat_map(|(name, value)| flag_args(name, value, env))
        .collect()
}

fn flag_args(name: &str, flag_value: &Value, env: &BTreeMap<String, String>) -> Vec<String> {
    match flag_value {
        Value::Scalar(value) => vec![scalar_arg(name, value, env)],
        Value::List(values) => values
            .iter()
            .map(|value| scalar_arg(name, value, env))
            .collect(),
        Value::Map(entries) => entries
            .iter()
            .map(|(key, value)| {
                let value = scalar_value(value, env);
                format!("--{name}={key}={value}")
            })
            .collect(),
    }
}

fn scalar_arg(name: &str, value: &Scalar, env: &BTreeMap<String, String>) -> String {
    let value = scalar_value(value, env);
    format!("--{name}={value}")
}

fn scalar_value(value: &Scalar, env: &BTreeMap<String, String>) -> String {
    match value {
        Scalar::Text(value) => env::expand_vars(value, env),
        Scalar::Bool(value) => value.to_string(),
        Scalar::Number(value) => value.to_string(),
    }
}
