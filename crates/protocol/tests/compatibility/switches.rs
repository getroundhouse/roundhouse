use protocol::client::switches::{Switch, Switches};
use protocol::model::Rev;

#[test]
fn an_older_hub_leaves_the_title_choice_unavailable() {
    #[rrpc::message]
    #[derive(Debug, PartialEq, Eq)]
    struct OlderSwitches {
        #[n(1)]
        through: Rev,
        #[n(2)]
        keep_awake: bool,
        #[n(10)]
        public_address_on: Option<bool>,
    }

    let older = || OlderSwitches { through: Rev::new(4), keep_awake: true, public_address_on: Some(false) };
    let mut read: Switches = rrpc::decode(&rrpc::encode(older()).unwrap()).unwrap();
    assert_eq!(read.value(Switch::PublicAddress), Some(false));
    assert_eq!(read.value(Switch::KeepTitlesUpToDate), None);
    read.keep_titles_up_to_date = Some(true);
    assert_eq!(rrpc::decode(&rrpc::encode(read).unwrap()), Ok(older()));
}
