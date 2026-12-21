use crate::client::reader::{Body, Item, ItemId, Order};
use crate::model::{Place, Seq};

pub fn item(seq: Seq, body: Body) -> Item {
    let position = Place::new(seq.get());
    Item::new(Order { position, id: ItemId { seq, member: 0 } }, position, 0, body)
}
