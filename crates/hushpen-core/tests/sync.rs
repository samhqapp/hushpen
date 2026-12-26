use hushpen_core::sync::{Collection, Cursor, Error, Replica};

const KEY: &[u8; 32] = &[5; 32];

fn page(peer: &Replica, cursor: Option<&Cursor>) -> Vec<u8> {
    peer.export(KEY, cursor, |_, _| Ok::<_, Error>(peer.id()))
        .unwrap()
}

#[test]
fn concurrent_writes_converge_in_every_delivery_order() {
    let sources = [Collection::Note, Collection::Dictation].map(|collection| {
        let mut peer = Replica::new().unwrap();
        peer.record(collection, "same".into(), false).unwrap();
        peer
    });
    for collection in [Collection::Note, Collection::Dictation] {
        let mut writers = [
            Replica::new().unwrap(),
            Replica::new().unwrap(),
            Replica::new().unwrap(),
        ];
        for writer in &mut writers {
            writer.record(collection, "same".into(), false).unwrap();
        }
        let winner = writers.iter().map(Replica::id).max().unwrap();
        for order in [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ] {
            let mut receiver = Replica::new().unwrap();
            let mut value = None;
            for index in order {
                let bytes = page(&writers[index], None);
                for change in receiver.apply::<String>(KEY, &bytes).unwrap() {
                    value = change.value;
                }
                assert!(receiver.apply::<String>(KEY, &bytes).unwrap().is_empty());
            }
            assert_eq!(value.as_deref(), Some(winner));
        }
    }
    // A cursor from a different stream must not skip the other collection.
    let mut receiver = Replica::new().unwrap();
    receiver
        .apply::<String>(KEY, &page(&sources[0], None))
        .unwrap();
    let foreign = receiver.cursor(sources[0].id()).unwrap();
    let second = page(&sources[1], Some(&foreign));
    assert_eq!(receiver.apply::<String>(KEY, &second).unwrap().len(), 1);
}
