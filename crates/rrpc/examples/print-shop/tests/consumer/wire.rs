use print_shop::{ALPN, Storefront};

use super::shop::title;

#[test]
fn the_identifier_pins_both_the_shop_and_rrpc_versions() {
    assert_eq!(ALPN, b"print-shop/2/rrpc/2");
}

#[test]
fn a_direction_includes_every_service_method() {
    let spec = Storefront::spec();
    assert_eq!(spec.direction, "Storefront");
    let names: Vec<_> = spec.methods.iter().map(|m| m.name).collect();
    assert_eq!(names, ["Catalog.rename", "Catalog.current", "Catalog.title", "Labels.rename", "Labels.current"]);
}

#[rrpc::message]
struct Old {
    #[n(1)]
    label: String,
}

#[rrpc::message(transparent)]
struct Id(u64);

#[rrpc::message]
struct New {
    #[n(2)]
    tag: Option<Id>,
    #[n(1)]
    renamed: String,
}

#[test]
fn a_nested_number_survives_a_rename_and_an_optional_addition() {
    let added = vec![New { tag: Some(Id(7)), renamed: String::from("poster") }];
    let old: Vec<Old> = rrpc::decode(&rrpc::encode(added).unwrap()).unwrap();
    assert_eq!(old[0].label, "poster");
    let current: Vec<New> = rrpc::decode(&rrpc::encode(old).unwrap()).unwrap();
    assert_eq!(current[0].renamed, "poster");
    assert!(current[0].tag.is_none());
    assert_eq!(rrpc::encode(title("a")).unwrap(), [0xa1, 1, 0x61, b'a']);
}
