use protocol::client::ErrorCode;
use protocol::model::{ProviderName, RepoUrl, WorkspaceStatus};
use protocol::worker::{BaseImagePrepared, PrepareBaseImage, RepoSource, WorkerRequest, WorkerResponse};

use crate::hub::stand_in_workers::hub_keeping_base_images;

fn remote_url() -> RepoUrl {
    RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap()
}

fn prepared(request: &WorkerRequest) -> Option<PrepareBaseImage> {
    let WorkerRequest::PrepareBaseImage(preparing) = request else { return None };
    Some(preparing.clone())
}

#[tokio::test]
async fn a_project_s_first_workspace_waits_for_its_image_and_each_one_is_a_copy_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), |_| None);
    let url = remote_url();
    hub.store.read_repo_url(&"r".into(), "/repo", Some(&url)).unwrap();

    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let second = hub.workspace_create("r".into(), Some("rowan".into()), None, None).await.unwrap();

    let images = asked.base_images_made();
    let [image] = images.as_slice() else { panic!("one image was to be made, and these were: {images:?}") };
    let expected = [
        (image.clone(), None),
        (first.instance_id.clone(), Some(image.clone())),
        (second.instance_id.clone(), Some(image.clone())),
    ];
    assert_eq!(asked.instances_made(), expected, "the image's machine, then a copy of it for each workspace");
    let preparing = asked.requests(prepared);
    let [preparing] = preparing.as_slice() else { panic!("one machine was to be set up: {preparing:?}") };
    let source = RepoSource::Clone { url: url.as_str().to_owned() };
    assert_eq!((preparing.repo_name.as_str(), &preparing.source, &preparing.script), ("repo", &source, &None));
    assert_eq!(hub.store.current_base_image(&"r".into(), &first.provider).unwrap().as_ref(), Some(image));
}

#[tokio::test]
async fn a_workspace_isn_t_made_where_its_project_s_image_can_t_be_built_and_the_image_s_machine_goes() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), |request| {
        let failed = BaseImagePrepared { code: Some(3), base_ref: "origin/main".into(), commit: "abc123".into() };
        prepared(request).map(|_| Ok(WorkerResponse::BaseImagePrepared(failed)))
    });
    hub.store.read_repo_url(&"r".into(), "/repo", Some(&remote_url())).unwrap();
    let before = hub.store.recorded_instances().unwrap();

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await;

    let refused = made.expect_err("a workspace was made with no image to copy");
    assert_eq!(refused.code, ErrorCode::Worker, "{refused:?}");
    assert!(refused.message.contains("exited with 3"), "{refused:?}");
    assert!(asked.base_images_made().is_empty(), "a machine whose script failed was kept as an image");
    let after = hub.store.recorded_instances().unwrap();
    assert_eq!(after, before, "the image's machine and the workspace's are both gone");
    assert_eq!(hub.store.current_base_image(&"r".into(), &ProviderName::from(ProviderName::LOCAL)).unwrap(), None);
}

#[tokio::test]
async fn a_workspace_put_back_from_its_archive_is_a_copy_of_its_project_s_image_too() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_keeping_base_images(dir.path(), |_| None);
    hub.store.read_repo_url(&"r".into(), "/repo", Some(&remote_url())).unwrap();
    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    hub.workspace_archive(made.id.clone(), false).await.unwrap();

    let restored = hub.workspace_restore(made.id.clone()).await.unwrap();

    assert_eq!(restored.status, WorkspaceStatus::Ready);
    let images = asked.base_images_made();
    let [image] = images.as_slice() else { panic!("one image was to be made, and these were: {images:?}") };
    let copy = (made.instance_id.clone(), Some(image.clone()));
    assert_eq!(asked.instances_made(), [(image.clone(), None), copy.clone(), copy], "made again from the same image");
}
