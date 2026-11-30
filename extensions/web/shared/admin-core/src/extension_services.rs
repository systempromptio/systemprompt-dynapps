//! The booted services view and core's subject-attribute source, carried
//! together.
//!
//! Every handler and service that reads the services config also resolves
//! subject attributes through the one set core builds at boot, so the two are
//! taken from the extension context (or the authz-hook and marketplace factory
//! contexts) once and passed down as one value. It dereferences to the
//! [`ServicesView`], so services reads stay as they are.

use std::ops::Deref;
use std::sync::Arc;

use systemprompt::extension::prelude::ExtensionContext;
use systemprompt::governance::authz::AuthzHookContext;
use systemprompt::identifiers::UserId;
use systemprompt::manifest::services::ServicesView;
use systemprompt::marketplace::MarketplaceFactoryContext;
use systemprompt::models::authz::{
    RuleType, SubjectAttributeSource, SubjectAttributes, SubjectDimension, SubjectSourceError,
};

use crate::repositories::connector_discovery::ConnectorDiscoveryPolicy;

/// The services view and subject-attribute source an extension call reads,
/// plus the connector discovery policy the admin composition root loaded
/// (all-strict wherever it was not attached).
#[derive(Clone)]
pub struct ExtensionServices {
    view: ServicesView,
    subjects: Arc<dyn SubjectAttributeSource>,
    connector_discovery: Arc<ConnectorDiscoveryPolicy>,
}

impl std::fmt::Debug for ExtensionServices {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExtensionServices").finish_non_exhaustive()
    }
}

impl ExtensionServices {
    #[must_use]
    pub fn new(view: ServicesView, subjects: Arc<dyn SubjectAttributeSource>) -> Self {
        Self {
            view,
            subjects,
            connector_discovery: Arc::default(),
        }
    }

    #[must_use]
    pub fn with_connector_discovery(mut self, policy: ConnectorDiscoveryPolicy) -> Self {
        self.connector_discovery = Arc::new(policy);
        self
    }

    #[must_use]
    pub fn from_context(ctx: &dyn ExtensionContext) -> Self {
        Self::new(ctx.services(), ctx.subject_attributes())
    }

    #[must_use]
    pub fn from_hook(ctx: &AuthzHookContext) -> Self {
        Self::new(ctx.services.clone(), Arc::new(ctx.subjects.clone()))
    }

    #[must_use]
    pub fn from_marketplace(ctx: &MarketplaceFactoryContext) -> Self {
        Self::new(ctx.services.clone(), Arc::new(ctx.subjects.clone()))
    }

    #[must_use]
    pub const fn view(&self) -> &ServicesView {
        &self.view
    }

    #[must_use]
    pub fn connector_discovery(&self) -> &ConnectorDiscoveryPolicy {
        &self.connector_discovery
    }

    #[must_use]
    pub fn dimensions(&self) -> &[SubjectDimension] {
        self.subjects.dimensions()
    }

    pub async fn subject_attributes(
        &self,
        user: &UserId,
    ) -> Result<SubjectAttributes, SubjectSourceError> {
        self.subjects.resolve_all(user).await
    }

    // Why: a reader that a dimension's own provider calls back into must leave
    // that dimension out or recurse; left out, its rules match no one.
    pub async fn subject_attributes_without(
        &self,
        user: &UserId,
        excluded: &RuleType,
    ) -> Result<SubjectAttributes, SubjectSourceError> {
        let mut attributes = SubjectAttributes::new();
        for dimension in self
            .dimensions()
            .iter()
            .filter(|d| &d.rule_type != excluded)
        {
            let values = self.subjects.values_for(user, dimension).await?;
            attributes.insert(dimension.rule_type.clone(), values);
        }
        Ok(attributes)
    }
}

impl Deref for ExtensionServices {
    type Target = ServicesView;

    fn deref(&self) -> &ServicesView {
        &self.view
    }
}
