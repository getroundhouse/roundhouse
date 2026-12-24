//! A proofreader edits the plate they opened. A replacement can occupy the same press.

use std::future::ready;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use rrpc::{Context, HandlerResult};
use uuid::Uuid;

use super::transport::local;

#[rrpc::message(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PlateId([u8; 16]);

#[rrpc::message]
#[derive(Clone, Debug, PartialEq, Eq)]
struct Plate {
    #[n(1)]
    id: PlateId,
    #[n(2)]
    text: String,
}

#[rrpc::message]
#[derive(Debug, PartialEq, Eq)]
enum Save {
    #[n(1)]
    Saved,
    #[n(2)]
    Replaced,
}

// One interactive budget covers both hops.
const EDIT: Duration = Duration::from_secs(3);

#[rrpc::service]
trait Plates {
    #[rpc(timeout = EDIT)]
    fn current() -> Query<Plate>;

    #[rpc(timeout = EDIT)]
    fn save(draft: Plate) -> Command<Save>;
}

#[rrpc::protocol]
trait ToDesk: Plates {}

#[rrpc::protocol]
trait ToPress: Plates {}

struct Desk(PlatesClient);

impl Plates for Desk {
    async fn current(&self, cx: Context) -> HandlerResult<Plate> {
        cx.reply(self.0.current().until(cx.deadline()).await?)
    }

    async fn save(&self, cx: Context, draft: Plate) -> HandlerResult<Save> {
        cx.reply(self.0.save(draft).until(cx.deadline()).await?)
    }
}

#[derive(Clone)]
struct Press(Arc<Mutex<Plate>>);

impl Plates for Press {
    fn current(&self, cx: Context) -> impl Future<Output = HandlerResult<Plate>> {
        ready(cx.reply(self.0.lock().clone()))
    }

    fn save(&self, cx: Context, draft: Plate) -> impl Future<Output = HandlerResult<Save>> {
        // Only the press can keep the plate in place between the check and the write.
        let mut current = self.0.lock();
        if current.id != draft.id {
            return ready(cx.reply(Save::Replaced));
        }
        current.text = draft.text;
        ready(cx.reply(Save::Saved))
    }
}

fn mount(text: &str) -> Plate {
    Plate { id: PlateId(*Uuid::new_v4().as_bytes()), text: text.into() }
}

#[tokio::test]
async fn a_late_save_cannot_change_a_replacement_plate() {
    let press = Press(Arc::new(Mutex::new(mount("Original"))));
    let to_press = local(ToPress::server(press.clone()));
    let desk = Desk(PlatesClient::new(to_press.client()));
    let to_desk = local(ToDesk::server(desk));
    let editor = PlatesClient::new(to_desk.client());
    let mut draft = editor.current().await.unwrap();
    draft.text = "Revised".into();
    assert_eq!(editor.save(draft.clone()).await, Ok(Save::Saved));
    assert_eq!(editor.current().await.unwrap(), draft);

    let next = mount("Revised");
    *press.0.lock() = next.clone();
    draft.text = "Late correction".into();
    assert_eq!(editor.save(draft).await, Ok(Save::Replaced));
    assert_eq!(editor.current().await.unwrap(), next);
}
