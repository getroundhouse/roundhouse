use anyhow::Context as _;
use aws_sdk_route53::Client;
use aws_sdk_route53::types::{
    Change, ChangeAction, ChangeBatch, ChangeStatus, ResourceRecord, ResourceRecordSet, RrType,
};
use public_address::HubName;

use crate::{ChangeId, Dns, Record, Value};

/// How long a resolver can keep an answer, so a hub's new iroh key is used within a minute or so.
const TTL_S: i64 = 60;

pub(crate) struct Route53 {
    pub(crate) client: Client,
    pub(crate) zone: String,
    /// The domain the zone is for.
    pub(crate) domain: String,
}

impl Route53 {
    async fn change(&self, action: &ChangeAction, records: Vec<ResourceRecordSet>) -> anyhow::Result<ChangeId> {
        let changes = records
            .into_iter()
            .map(|record| Change::builder().action(action.clone()).resource_record_set(record).build())
            .collect::<Result<_, _>>()?;
        let answer = self
            .client
            .change_resource_record_sets()
            .hosted_zone_id(&self.zone)
            .change_batch(ChangeBatch::builder().set_changes(Some(changes)).build()?)
            .send()
            .await
            .with_context(|| format!("changing DNS records ({action})"))?;
        Ok(ChangeId(answer.change_info.context("Route 53 gave no change")?.id))
    }
}

impl Dns for Route53 {
    async fn set(&self, records: Vec<Record>) -> anyhow::Result<ChangeId> {
        let records = records.into_iter().map(record_set).collect::<anyhow::Result<_>>()?;
        self.change(&ChangeAction::Upsert, records).await
    }

    async fn is_everywhere(&self, change: &ChangeId) -> anyhow::Result<bool> {
        let change = self.client.get_change().id(&change.0).send().await.context("reading a DNS change")?;
        Ok(change.change_info.context("Route 53 gave no change")?.status == ChangeStatus::Insync)
    }

    async fn remove(&self, hub: HubName) -> anyhow::Result<()> {
        let name = format!("{hub}.{}", self.domain);
        // Route 53 sorts names by their labels from the last to the first, so all of a hub's come together after its
        // own name.
        let listed = self
            .client
            .list_resource_record_sets()
            .hosted_zone_id(&self.zone)
            .start_record_name(&name)
            .send()
            .await
            .context("listing a hub's DNS records")?;
        let under = format!(".{name}.");
        let records: Vec<_> =
            listed.resource_record_sets.into_iter().take_while(|record| record.name.ends_with(&under)).collect();
        if !records.is_empty() {
            self.change(&ChangeAction::Delete, records).await?;
        }
        Ok(())
    }
}

fn record_set(record: Record) -> anyhow::Result<ResourceRecordSet> {
    let (kind, value) = match record.value {
        Value::Cname(hostname) => (RrType::Cname, hostname),
        Value::Txt(text) => (RrType::Txt, format!("\"{text}\"")),
    };
    Ok(ResourceRecordSet::builder()
        .name(record.name)
        .r#type(kind)
        .ttl(TTL_S)
        .resource_records(ResourceRecord::builder().value(value).build()?)
        .build()?)
}
