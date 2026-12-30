use protocol::capability::settings::Settings;
use protocol::model::{CacheRequest, CacheTtl, ModelName};
use protocol::prompt::Prompt;

use crate::hub::stand_in_workers::{a_turn, cache_held, hub_with_stand_in_workers};

fn on_model(model: ModelName) -> Settings {
    Settings { model: Some(model), ..Settings::default() }
}

/// Another model's cache doesn't hold the conversation, so the next request finds nothing cached.
#[tokio::test]
async fn choosing_another_model_leaves_nothing_cached_and_choosing_the_same_leaves_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let chat = "s".into();
    let request = CacheRequest {
        sent_ms_ago: 0,
        ttl: Some(CacheTtl::OneHour),
        read_tokens: 0,
        written_tokens: 80_000,
        model: None,
        first_for_prompt: true,
    };
    a_turn(&hub, &asked, &chat, Prompt::new("go"), Some(request)).await;
    let cached = cache_held(&hub, &chat);

    let scheduler = hub.scheduler(&chat).await.unwrap();
    scheduler.configure(None, |(choice, _)| Ok(on_model(choice.model))).await.unwrap();
    scheduler.reconsider().await.unwrap();
    let on_the_same = cache_held(&hub, &chat);
    scheduler.configure(None, |_| Ok(on_model(ModelName::named("haiku")))).await.unwrap();

    scheduler.reconsider().await.unwrap();
    assert_eq!(cached.as_ref().map(|held| held.tokens), Some(80_000));
    assert_eq!(on_the_same, cached, "the same model's cache still holds the conversation");
    assert_eq!(cache_held(&hub, &chat), None, "another model's holds none of it");
}
