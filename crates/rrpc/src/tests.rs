use crate::{Error, decode, encode};

#[rrpc::message(open)]
#[derive(Debug, PartialEq, Eq)]
enum State {
    #[n(7)]
    Ready,
    #[n(8)]
    Unknown,
    #[n(10)]
    Waiting {
        #[n(1)]
        count: u32,
    },
}

#[rrpc::message]
enum NewState {
    #[n(7)]
    Available,
    #[n(9)]
    Blocked(#[n(1)] String),
}

#[test]
fn an_open_enum_consumes_one_unrecognized_variant_including_its_payload() {
    let bytes = encode((NewState::Blocked("busy".into()), NewState::Available)).unwrap();
    assert_eq!(decode(&bytes), Ok((State::Unknown, State::Ready)));
    assert_eq!(encode(State::Ready), encode(NewState::Available));
    assert_eq!(decode::<State>(&[0x82, 7, 0xa1, 3, 1]), Ok(State::Ready));
    assert_eq!(decode::<State>(&[0x82, 10, 0xa1, 1, 4]), Ok(State::Waiting { count: 4 }));
}

#[test]
fn an_open_enum_still_requires_a_numbered_map_and_the_fields_of_a_known_variant() {
    for bytes in [
        &[0x82, 9][..],
        &[0x82, 7, 0xf6],
        &[0x82, 9, 0x80],
        &[0x82, 7, 0xa1, 0x60, 0],
        &[0x82, 10, 0xa0],
        &[0x82, 10, 0xa1, 1, 0x60],
    ] {
        assert_eq!(decode::<State>(bytes), Err(Error::Malformed), "{bytes:?}");
    }
}
