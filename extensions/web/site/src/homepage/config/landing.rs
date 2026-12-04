//! The front page as a download page (G86–G88): what Dynwork is, how to start, what it
//! includes and where to get it. Every line of copy, the version and the download links are
//! data, so shipping a new Dynwork changes `homepage.yaml` and a site render, never the
//! template.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingConfig {
    #[serde(default)]
    pub nav: Vec<LandingLink>,
    pub sign_in: LandingLink,
    pub hero: LandingHero,
    pub steps: LandingSteps,
    pub features: LandingFeatures,
    pub downloads: LandingDownloads,
    pub footer: LandingFooter,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingLink {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingHero {
    #[serde(default)]
    pub badge: Option<String>,
    #[serde(default)]
    pub badge_text: Option<String>,
    /// Where the badge leads: the release page, which lists every build.
    #[serde(default)]
    pub badge_url: Option<String>,
    pub title: String,
    #[serde(default)]
    pub title_highlight: Option<String>,
    pub subtitle: String,
    /// Prefix of the main button, followed by the visitor's platform ("Download for macOS").
    pub download_label: String,
    #[serde(default)]
    pub secondary: Option<LandingLink>,
    #[serde(default)]
    pub also_label: Option<String>,
    #[serde(default)]
    pub meta: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingSteps {
    pub eyebrow: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    pub items: Vec<LandingStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingStep {
    pub number: String,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingFeatures {
    pub eyebrow: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    pub items: Vec<LandingFeature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingFeature {
    /// One of the icons the template draws: `skills`, `connectors`, `shield`, `usage`.
    pub icon: String,
    pub title: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingDownloads {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    pub action: String,
    pub platforms: Vec<LandingPlatform>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingPlatform {
    /// `mac`, `win` or `linux`: picks the icon and the card the visitor's own system highlights.
    pub os: String,
    pub name: String,
    pub detail: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LandingFooter {
    pub text: String,
    #[serde(default)]
    pub links: Vec<LandingLink>,
}
