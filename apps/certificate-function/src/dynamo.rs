use std::collections::HashMap;

use anyhow::Context as _;
use aws_sdk_dynamodb::Client;
use aws_sdk_dynamodb::operation::update_item::UpdateItemError;
use aws_sdk_dynamodb::operation::update_item::builders::UpdateItemFluentBuilder;
use aws_sdk_dynamodb::types::{AttributeValue, ReturnValue};
use public_address::HubName;

use crate::{CertificateId, Day, Known, Network, Order, Table};

/// A table in `DynamoDB` whose key is `id`, and which deletes an item once its `expires_at` has passed.
///
/// A person sets `blocked` to true on a hub's item to block it.
pub(crate) struct Dynamo {
    pub(crate) client: Client,
    pub(crate) table: String,
}

impl Dynamo {
    fn update(&self, id: String) -> UpdateItemFluentBuilder {
        self.client.update_item().table_name(&self.table).key("id", AttributeValue::S(id))
    }

    async fn save(&self, hub: HubName, attribute: &str, value: String) -> anyhow::Result<()> {
        self.update(hub_id(hub))
            .update_expression("SET #attribute = :value")
            .expression_attribute_names("#attribute", attribute)
            .expression_attribute_values(":value", AttributeValue::S(value))
            .send()
            .await
            .with_context(|| format!("saving a hub's {attribute}"))?;
        Ok(())
    }
}

impl Table for Dynamo {
    async fn known(&self, hub: HubName) -> anyhow::Result<Option<Known>> {
        let found = self
            .client
            .get_item()
            .table_name(&self.table)
            .key("id", AttributeValue::S(hub_id(hub)))
            .consistent_read(true)
            .send()
            .await
            .context("reading what's known of a hub")?;
        found.item.as_ref().map(known).transpose()
    }

    async fn note_request(&self, hub: HubName, sent_at_ms: u64) -> anyhow::Result<bool> {
        let noted = self
            .update(hub_id(hub))
            .update_expression("SET sent_at_ms = :sent")
            .condition_expression("attribute_not_exists(sent_at_ms) OR sent_at_ms < :sent")
            .expression_attribute_values(":sent", AttributeValue::N(sent_at_ms.to_string()))
            .send()
            .await;
        match noted {
            Ok(_) => Ok(true),
            Err(error)
                if error.as_service_error().is_some_and(UpdateItemError::is_conditional_check_failed_exception) =>
            {
                Ok(false)
            }
            Err(error) => Err(error).context("noting a hub's request"),
        }
    }

    async fn save_order(&self, hub: HubName, order: &Order) -> anyhow::Result<()> {
        self.save(hub, ORDER, serde_json::to_string(order)?).await
    }

    async fn save_certificate(&self, hub: HubName, id: &CertificateId) -> anyhow::Result<()> {
        self.save(hub, CERTIFICATE, id.0.clone()).await
    }

    async fn count_new_hub(&self, from: Network, day: Day) -> anyhow::Result<u32> {
        // An IP address is kept no longer than the logs keep it.
        let expires_at = (day.0 + 2) * 24 * 60 * 60;
        let counted = self
            .update(format!("new-hubs#{from}#{}", day.0))
            .update_expression("SET expires_at = :expires ADD new_hubs :one")
            .expression_attribute_values(":expires", AttributeValue::N(expires_at.to_string()))
            .expression_attribute_values(":one", AttributeValue::N("1".to_owned()))
            .return_values(ReturnValue::UpdatedNew)
            .send()
            .await
            .context("counting a new hub")?;
        let count =
            counted.attributes.as_ref().and_then(|item| item.get("new_hubs")).context("no count of new hubs")?;
        Ok(count.as_n().ok().context("a count that isn't a number")?.parse()?)
    }
}

const ORDER: &str = "certificate_order";
const CERTIFICATE: &str = "certificate_id";

fn hub_id(hub: HubName) -> String {
    format!("hub#{hub}")
}

fn known(item: &HashMap<String, AttributeValue>) -> anyhow::Result<Known> {
    let text = |name: &str| {
        item.get(name).map(|value| value.as_s().ok().with_context(|| format!("a hub's {name} isn't text"))).transpose()
    };
    // Anything but `false` blocks, so a person who writes "true" as text blocks the hub all the same.
    let blocked = item.get("blocked").is_some_and(|value| value != &AttributeValue::Bool(false));
    Ok(Known {
        blocked,
        order: text(ORDER)?.map(|order| serde_json::from_str(order)).transpose().context("reading a hub's order")?,
        certificate: text(CERTIFICATE)?.map(|id| CertificateId(id.clone())),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hub_is_blocked_by_anything_but_false() {
        let blocked = |value| known(&HashMap::from([("blocked".to_owned(), value)])).unwrap().blocked;

        assert!(blocked(AttributeValue::Bool(true)));
        assert!(blocked(AttributeValue::S("true".to_owned())));
        assert!(!blocked(AttributeValue::Bool(false)));
        assert!(!known(&HashMap::new()).unwrap().blocked);
    }
}
