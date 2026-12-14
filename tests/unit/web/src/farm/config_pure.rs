//! `services/web/config/farm.yaml`: farm-api's URL and the external MCP
//! server whose signed identity the console reads with; never a credential.

use systemprompt_web_admin_agent_farm::config::{CONFIG_FILE, DEFAULT_IDENTITY_SERVER, FarmConfig};

use super::common::TestResult;

#[test]
fn an_empty_or_missing_file_is_a_console_without_a_farm() -> TestResult {
    assert_eq!(FarmConfig::parse("")?, FarmConfig::default());
    assert_eq!(
        FarmConfig::parse("# only a comment\n")?,
        FarmConfig::default()
    );
    let dir = tempfile::tempdir()?;
    assert_eq!(FarmConfig::load(dir.path()), FarmConfig::default());
    assert_eq!(
        FarmConfig::default().identity_server,
        DEFAULT_IDENTITY_SERVER
    );
    Ok(())
}

#[test]
fn the_file_names_the_url_and_the_identity_server_and_rejects_unknown_keys() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(CONFIG_FILE);
    std::fs::create_dir_all(path.parent().ok_or("no parent")?)?;
    std::fs::write(
        &path,
        "api_url: https://farm.example/farm/api/v1\nidentity_server: other-farm\n",
    )?;
    let config = FarmConfig::load(dir.path());
    assert_eq!(config.api_url, "https://farm.example/farm/api/v1");
    assert_eq!(config.identity_server, "other-farm");

    assert!(FarmConfig::parse("api_url: x\ntoken: s3cr3t\n").is_err());
    std::fs::write(&path, "api_url: x\ntoken: s3cr3t\n")?;
    assert_eq!(FarmConfig::load(dir.path()), FarmConfig::default());
    Ok(())
}

#[test]
fn the_repository_file_names_no_farm_and_holds_no_token() -> TestResult {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../services");
    let text = std::fs::read_to_string(root.join(CONFIG_FILE))?;
    let config = FarmConfig::parse(&text)?;
    assert_eq!(config, FarmConfig::default());
    Ok(())
}
