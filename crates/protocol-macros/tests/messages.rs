use protocol_macros::message;

#[message]
#[derive(Debug, PartialEq)]
struct Update<R> {
    #[n(1)]
    record: R,
    #[n(2)]
    sequence: u8,
}

#[message]
#[derive(Debug, PartialEq)]
struct Earlier {
    #[n(1)]
    id: u8,
}

#[message]
#[derive(Debug, PartialEq)]
struct Later {
    #[n(5)]
    extra: Option<u8>,
    #[n(1)]
    renamed_id: u8,
}

#[test]
fn absent_fields_take_no_space_even_with_gaps_in_the_numbers() {
    let record = Later { extra: None, renamed_id: 7 };
    assert_eq!(minicbor::to_vec(record).unwrap(), [0xa1, 1, 7]);
}

#[test]
fn adding_a_nested_field_never_changes_the_sequence_after_it() {
    let earlier = Update { record: Earlier { id: 7 }, sequence: 42 };
    let later = Update { record: Later { renamed_id: 7, extra: Some(9) }, sequence: 42 };

    let read: Update<Earlier> = minicbor::decode(&minicbor::to_vec(&later).unwrap()).unwrap();
    assert_eq!(read, earlier);
    let read: Update<Later> = minicbor::decode(&minicbor::to_vec(earlier).unwrap()).unwrap();
    assert_eq!(read, Update { record: Later { renamed_id: 7, extra: None }, sequence: 42 });
}

#[test]
fn a_reader_refuses_a_message_without_its_required_field() {
    assert!(minicbor::decode::<Later>(&[0xa1, 5, 9]).is_err());
}
