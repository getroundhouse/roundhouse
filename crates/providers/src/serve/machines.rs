//! The inherited pipes identify the parent. Its hub ID scopes the instances this child can manage.

use std::sync::{Arc, OnceLock};

use protocol::model::ProviderDeclaration;
use protocol::provider::inventory::{Instances, Inventory};
use protocol::provider::machines::{Binding, Declaration, Machines, OpenOutcome};
use protocol::provider::v2::{HubToProvider, ProviderV2};
use rrpc::{Context, Error, HandlerResult, Side};
use rrpc_runtime::{Connection, Limits};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::OnceCell;

use super::inventory::Scans;
use crate::{Provider, ProviderError};

/// Both ends must have selected Provider 2 before using either pipe.
pub async fn serve_v2(
    make: impl Fn(&Binding) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync + 'static,
    build: &'static str,
    reader: impl AsyncRead + Unpin + Send + 'static,
    writer: impl AsyncWrite + Unpin + Send + 'static,
) -> rrpc::Result<()> {
    let pipes = rrpc_stdio::negotiate_profile::<ProviderV2>(
        reader,
        writer,
        Side::Responder,
        b"parent".to_vec(),
        Limits::default(),
    )
    .await?;
    let service = Service { make, build, bound: OnceLock::new() };
    let rpc = Connection::<ProviderV2>::builder(pipes).serve(HubToProvider::server(service)).start()?;
    let reason = rpc.closed().await;
    if reason == Error::Disconnected { Ok(()) } else { Err(reason) }
}

struct Service<F> {
    make: F,
    build: &'static str,
    bound: OnceLock<Bound>,
}

struct Bound {
    binding: Binding,
    provider: Result<Arc<dyn Provider>, ProviderError>,
    opened: OnceCell<Opened>,
}

struct Opened {
    declaration: Declaration,
    scans: Arc<Scans>,
}

impl<F> Machines for Service<F>
where
    F: Fn(&Binding) -> Result<Arc<dyn Provider>, ProviderError> + Send + Sync + 'static,
{
    async fn open(&self, cx: Context, binding: Binding) -> HandlerResult<OpenOutcome> {
        if !binding.is_valid() {
            return Err(Error::Malformed);
        }
        // Pin the binding before the first await. A cancelled environment read cannot free this child for another hub.
        let bound = self.bound.get_or_init(|| Bound {
            provider: (self.make)(&binding),
            binding: binding.clone(),
            opened: OnceCell::new(),
        });
        if bound.binding != binding {
            return cx.reply(OpenOutcome::AlreadyBound);
        }
        let Ok(provider) = &bound.provider else {
            return cx.reply(OpenOutcome::Unavailable);
        };
        let declared = bound
            .opened
            .get_or_try_init(|| async {
                let declaration = ProviderDeclaration {
                    environment: provider.environment().await.map_err(|_| Error::Unavailable)?,
                    info: provider.info().await,
                    capabilities: provider.capabilities(),
                };
                let declaration = Declaration::new(provider.name().into(), self.build.into(), declaration);
                declaration.validate()?;
                Ok(Opened { declaration, scans: Arc::new(Scans::new(provider.clone())) })
            })
            .await;
        match declared {
            Ok(opened) => cx.reply(OpenOutcome::Opened(opened.declaration.clone())),
            Err(Error::Unavailable) => cx.reply(OpenOutcome::Unavailable),
            Err(error) => Err(error),
        }
    }
}

impl<F: Send + Sync + 'static> Instances for Service<F> {
    fn inventory(&self, cx: Context) -> impl Future<Output = rrpc::Result<rrpc::Feed<Inventory, Inventory>>> {
        let opened = self.bound.get().and_then(|bound| bound.opened.get());
        std::future::ready(opened.ok_or(Error::Unauthorized).map(|child| child.scans.register(&cx)))
    }
}
