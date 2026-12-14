#![cfg(test)]
//! What the app tells its hub of whether someone could be working in it, which holds back a hub that updates itself.

use gpui_kit::TestAppContext;
use test_hub::TestHub;

use crate::support::Phone;

#[gpui_kit::test]
fn the_hub_hears_the_app_isnt_in_use_while_its_off_screen(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let asked = hub.asked();
    let mut phone = Phone::open_on(cx, &hub);
    let told = || asked.last("client_in_use")?.get("in_use")?.as_bool();
    phone.wait("the hub", |phone| phone.hub_shown().is_some_and(|key| phone.is_connected_to(&key)));
    let on_screen = told();

    phone.take_off_screen();
    phone.wait("the hub to hear the app went off screen", |_| told() == Some(false));
    phone.put_on_screen();
    phone.wait("the hub to hear it came back", |_| told() == Some(true));

    assert_eq!(on_screen, None, "said so on screen, which the hub takes a new connection to be");
}
