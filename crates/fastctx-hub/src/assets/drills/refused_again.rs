//! A drill of what the hub declines to make: an epoch whose only use is to
//! send again records it refused there twice, given once in a while rather
//! than each time a device asks, and a stream's succession given whole on
//! the control connection when it is longer than parts carry, refused before
//! any of it is read, witnessed or signed. Both through the hub's own asset
//! requests and a device's own library: what it truncates, the epoch it is
//! given and what it commits again.
use crate::assets::serve::{Room, Whole};
use crate::assets::*;
use fastctx_content::v2::{Commit, EpochFact, Header, KindRecord, Library, RawFrame};
use fastctx_content::{Record, State};
use fastctx_net::directory::{Kind, Member};
use fastctx_net::sign::{Domain, SecretKey};
use fastctx_net::wire::Told;
use fastctx_types::assets::{Frame, Readers, Received, Reply, Request};
use fastctx_types::{AccountName, MachineName};

struct Machine(SecretKey);
impl fastctx_content::v2::Signer for Machine {
    fn device(&self) -> [u8; 32] {
        *self.0.public().as_bytes()
    }
    fn key(&self) -> [u8; 32] {
        *self.0.public().as_bytes()
    }
    fn sign(&self, header: &[u8]) -> Vec<u8> {
        self.0.sign(Domain::SyncSourceBatch, header).to_bytes().to_vec()
    }
}

fn member(name: &str, key: &SecretKey, account: &AccountName) -> Arc<Member> {
    Arc::new(Member {
        name: MachineName::try_from(name.to_string()).unwrap(),
        was: Vec::new(),
        key: key.public(),
        kind: Kind::Computer,
        logins: [account.clone()].into_iter().collect(),
        home: Some(account.clone()),
        managed: false,
        code: None,
        group: None,
        direct: Vec::new(),
        relay: Vec::new(),
        added: jiff::Timestamp::now(),
        online: false,
        since: None,
        through: None,
        reach: None,
        paths: None,
        strain: None,
        workbench: None,
        desktop_target: None,
        numbers: None,
        settled: None,
    })
}

/// A record of `kind`: kind 1 the hub takes in a timeline; a job's facts
/// (20) and its output (21) it refuses there, their streams being others.
fn record(kind: u16, item: &str, body: &str) -> KindRecord {
    KindRecord {
        kind,
        schema: 1,
        record: Record {
            item: item.as_bytes().to_vec(),
            order: item.as_bytes().to_vec(),
            state: State::Is { body: body.as_bytes().to_vec(), objects: vec![] },
        },
    }
}

fn frame(raw: &RawFrame) -> Frame {
    Frame {
        header: raw.header.clone().into(),
        signature: raw.signature.clone().into(),
        body: raw.body.clone().into(),
        apart: 0,
    }
}

#[test]
fn declines_what_cannot_go_or_only_goes_again() {
    let base = std::env::temp_dir().join(format!("hub-refused-again-drill-{}", std::process::id()));
    let _ = fastctx_platform::disk::remove_dir_all(&base);
    fastctx_platform::disk::create_dir_all(&base).unwrap();
    let dir = base.join("hub");
    let address: std::net::SocketAddr = "127.0.0.1:1".parse().unwrap();
    let root = AccountName::try_from("root".to_string()).unwrap();
    crate::init(
        &dir,
        crate::New {
            name: fastctx_types::HubName::try_from("lab".to_string()).unwrap(),
            public: vec![address],
            listen: address,
            admin: root.clone(),
            password: "a long enough password 123".into(),
        },
    )
    .unwrap();
    let mut store = crate::store::Store::open_logged(&dir, None).unwrap();
    let assets = Assets::open(&dir, store.hub.id.as_str(), store.shelf.0.clone()).unwrap();
    store.witness = Some(assets.witness.clone());
    let k1 = SecretKey::generate().unwrap();
    store.book.directory.members.push(member("m1", &k1, &root));
    store.book_edit = crate::store::BookEdit::Full;
    store.save_book().unwrap();
    let m1 = MachineName::try_from("m1".to_string()).unwrap();
    let ask = |request: Request, most: Option<usize>| {
        serve::ask_in(
            &assets,
            &store.indexed(),
            &String::new,
            &m1,
            &k1.public(),
            request,
            Room::Control,
            Whole::Turned,
            most,
        )
    };
    let producer_dir = base.join("m1-assets");
    fastctx_platform::disk::create_dir_all(&producer_dir).unwrap();
    let (producer, _) = Library::open(&producer_dir).unwrap();
    let signer: Arc<dyn fastctx_content::v2::Signer> = Arc::new(Machine(SecretKey::from_seed(&k1.seed())));
    let readers = Readers::Conversation { openers: vec![root.clone()], born_on: Some(m1.clone()) };
    // A conversation of m1's, described by the hub and held by m1.
    let describe = |name: &str| {
        let scope = format!("c/{}/m1/{name}", assets.id);
        let request = Request::Describe {
            scope: scope.clone(),
            readers: readers.clone(),
            classes: fastctx_types::assets::conversation_classes(),
            born: Default::default(),
            begun: None,
        };
        let Reply::Described { descriptor } = ask(request, None).unwrap() else { panic!("described") };
        producer.install(&scope, descriptor.fact.0.clone(), 1).unwrap();
        scope
    };
    let commit = |scope: &str, records: Vec<KindRecord>| {
        let holding = producer.holding(scope).unwrap().unwrap();
        let commit = Commit {
            scope: scope.into(),
            stream: "timeline".into(),
            records,
            leases: vec![],
            durable: true,
            op: None,
            holding,
        };
        producer.raw_commit(commit, signer.clone()).unwrap();
    };
    // The frame m1 holds at `from`, taken by the hub, and its header.
    let take = |scope: &str, from: u64| {
        let raw = producer.export(scope, "timeline", from, 1).unwrap().remove(0);
        let header = Header::decode(&raw.header).unwrap();
        let request = Request::Take { scope: scope.into(), frame: frame(&raw), proven: vec![], staged: 0 };
        let Reply::Received { received } = ask(request, None).unwrap() else { panic!("received") };
        (received, header)
    };
    // A new epoch asked for at `next`, as a device asks for one, and taken up
    // by m1's library once given.
    let renew = |scope: &str, next: u64, head: [u8; 32]| -> Result<u64, String> {
        let request =
            Request::Epoch { scope: scope.into(), stream: "timeline".into(), next, head: head.to_vec().into() };
        let Reply::Epoch { descriptor } = ask(request, None)? else { panic!("an epoch") };
        let fact = EpochFact::decode(&descriptor.fact.0).unwrap();
        producer
            .new_epoch_following(scope, "timeline", fact.epoch, descriptor.fact.0.clone(), next, Some(fact.follows))
            .unwrap();
        Ok(fact.epoch)
    };
    let epochs = |scope: &str| {
        let request = Request::Succession { scope: scope.into(), stream: "timeline".into(), same: None, marks: None };
        let Reply::Succession { epochs, .. } = ask(request, None).unwrap() else { panic!("a succession") };
        epochs.len()
    };

    // A device that sends the records the hub refused again, as they were,
    // in each new epoch it is given: after the epoch the first refusal opens
    // and one more for the same records refused again, it is given none, and
    // the stream's succession stops growing.
    let stuck = describe("stuck");
    commit(&stuck, vec![record(1, "a", "taken")]);
    let (received, first) = take(&stuck, 0);
    assert!(matches!(received, Received::Applied { .. }), "{received:?}");
    let head = first.chain();
    commit(&stuck, vec![record(21, "x", "refused")]);
    let (received, _) = take(&stuck, 1);
    assert!(matches!(received, Received::Rejected { from: 1, .. }), "{received:?}");
    let (mut opened, mut declined) = (Vec::new(), Vec::new());
    for round in 0..6 {
        producer.rejected(&stuck, "timeline", 1).unwrap();
        match renew(&stuck, 1, head) {
            Ok(epoch) => opened.push(epoch),
            // The device's pass fails here, and it asks again on the next.
            Err(why) => {
                declined.push(why);
                continue;
            }
        }
        assert!(producer.resubmit(&stuck, "timeline", 64, signer.clone()).unwrap() > 0, "round {round}");
        let (received, header) = take(&stuck, 1);
        assert!(matches!(received, Received::Rejected { from: 1, .. }), "round {round}: {received:?}");
        assert_eq!(Some(&header.epoch), opened.last(), "round {round}");
    }
    assert_eq!(opened, vec![1, 2]);
    assert_eq!(declined.len(), 4);
    for why in &declined {
        assert!(why.contains("came again as they were") && why.contains("records of kind 21"), "{why}");
    }
    assert_eq!(epochs(&stuck), 3);

    // An asking for such an epoch that opens none, its chain value not the
    // stream's, takes no turn: the next asking, right, is given it.
    let unlucky = describe("unlucky");
    commit(&unlucky, vec![record(1, "a", "taken")]);
    let (_, first) = take(&unlucky, 0);
    let head = first.chain();
    commit(&unlucky, vec![record(21, "x", "refused")]);
    assert!(matches!(take(&unlucky, 1).0, Received::Rejected { from: 1, .. }));
    producer.rejected(&unlucky, "timeline", 1).unwrap();
    assert_eq!(renew(&unlucky, 1, head), Ok(1));
    assert!(producer.resubmit(&unlucky, "timeline", 64, signer.clone()).unwrap() > 0);
    assert!(matches!(take(&unlucky, 1).0, Received::Rejected { from: 1, .. }));
    producer.rejected(&unlucky, "timeline", 1).unwrap();
    let wrong = renew(&unlucky, 1, [7; 32]).unwrap_err();
    assert!(!wrong.contains("came again as they were"), "{wrong}");
    assert_eq!(renew(&unlucky, 1, head), Ok(2));
    assert!(producer.resubmit(&unlucky, "timeline", 64, signer.clone()).unwrap() > 0);
    assert!(matches!(take(&unlucky, 1).0, Received::Rejected { from: 1, .. }));
    producer.rejected(&unlucky, "timeline", 1).unwrap();
    assert!(renew(&unlucky, 1, head).unwrap_err().contains("came again as they were"));

    // A device that gives a refused record up and sends other records is
    // given its epoch, refused or not those are.
    let mended = describe("mended");
    commit(&mended, vec![record(1, "a", "taken")]);
    let (_, first) = take(&mended, 0);
    let head = first.chain();
    commit(&mended, vec![record(21, "x", "refused")]);
    assert!(matches!(take(&mended, 1).0, Received::Rejected { from: 1, .. }));
    producer.rejected(&mended, "timeline", 1).unwrap();
    assert_eq!(renew(&mended, 1, head), Ok(1));
    let give_up = || {
        for waiting in producer.resubmits(&mended, "timeline", 64).unwrap() {
            producer.refuse(&mended, "timeline", waiting.id, "given up").unwrap();
        }
    };
    give_up();
    commit(&mended, vec![record(20, "y", "refused as well")]);
    let (received, _) = take(&mended, 1);
    assert!(matches!(received, Received::Rejected { from: 1, .. }), "{received:?}");
    producer.rejected(&mended, "timeline", 1).unwrap();
    assert_eq!(renew(&mended, 1, head), Ok(2), "other records refused there are no records sent again");
    give_up();
    commit(&mended, vec![record(1, "b", "taken as well")]);
    let (received, header) = take(&mended, 1);
    assert!(matches!(received, Received::Applied { .. }), "{received:?}");
    assert_eq!(header.epoch, 2);

    // A succession given whole on the control connection: given while its
    // JSON is no longer than parts carry, refused once one byte longer just
    // as the connection refuses it once made; with a mark of the same facts
    // the asker is told they stand, however little room there is.
    let long = describe("long");
    commit(&long, vec![record(1, "a", "taken")]);
    let (_, first) = take(&long, 0);
    for _ in 0..24 {
        renew(&long, 1, first.chain()).unwrap();
    }
    let succession = |marks: Option<bool>, same: Option<Vec<u8>>, most: Option<usize>| {
        let request =
            Request::Succession { scope: long.clone(), stream: "timeline".into(), same: same.map(Into::into), marks };
        ask(request, most)
    };
    let Ok(Reply::Succession { epochs, gaps, mark: None, unchanged: None }) = succession(None, None, None) else {
        panic!("given whole")
    };
    assert_eq!(epochs.len(), 25);
    let whole: Result<Told, String> =
        Ok(Told::Assets { reply: Reply::Succession { epochs, gaps, mark: None, unchanged: None } });
    let bytes = serde_json::to_string(&whole).unwrap().len();
    assert!(matches!(succession(None, None, Some(bytes)), Ok(Reply::Succession { .. })));
    assert_eq!(succession(None, None, Some(bytes - 1)), Err(crate::outq::too_large_in_parts(bytes)));
    let Ok(Reply::Succession { mark: Some(mark), .. }) = succession(Some(true), None, Some(bytes)) else {
        panic!("given whole with the mark of its facts")
    };
    assert_eq!(succession(Some(true), None, Some(bytes - 1)), Err(crate::outq::too_large_in_parts(bytes)));
    assert!(matches!(
        succession(Some(true), Some(mark.0.clone()), Some(1)),
        Ok(Reply::Succession { unchanged: Some(_), .. })
    ));
    let mut another = mark.0.clone();
    another[0] ^= 1;
    assert_eq!(succession(Some(true), Some(another), Some(bytes - 1)), Err(crate::outq::too_large_in_parts(bytes)));
    let _ = fastctx_platform::disk::remove_dir_all(&base);
}
