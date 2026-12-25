/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/26 00:23:35.461845
+ Revised: 	2026/12/26 00:23:35.461845
*/

//! An answer taken piece by piece.

use std::io;
use std::time::Duration;

use renar_fake_service::{Canned, FakeService};
use renar_outside_http::{Client, Extras, NotTaken, Unanswered};

const WAIT: Duration = Duration::from_secs(20);

async fn serving(status: u16, body: Vec<u8>) -> FakeService {
    let answer = Canned::new(status, "application/octet-stream", body);
    let service = FakeService::start(move |_| answer.clone()).await;
    service.expect("a port")
}

#[tokio::test]
async fn a_body_comes_in_pieces_and_in_order() {
    let body: Vec<u8> = (0..300_000_u32).flat_map(u32::to_le_bytes).collect();
    let service = serving(200, body.clone()).await;
    let client = Client::of_this_computer(WAIT);
    let (mut taken, mut largest) = (Vec::new(), 0);
    let done = client.get_in_pieces(service.address(), Extras::default(), |piece| {
        largest = largest.max(piece.len());
        taken.extend_from_slice(piece);
        Ok(())
    });
    done.await.expect("all of it");
    assert!(taken == body && largest < body.len());
}

#[tokio::test]
async fn it_ends_at_a_refusal_a_limit_or_a_full_disk() {
    let client = Client::of_this_computer(WAIT).at_most(100);
    let gone = serving(404, b"no such file".to_vec()).await;
    let none = |_: &[u8]| panic!("a refusal isn't the file");
    let refused = client.get_in_pieces(gone.address(), Extras::default(), none);
    assert!(matches!(refused.await, Err(NotTaken::Refused(404))));
    let long = serving(200, vec![0; 101]).await;
    let refused = client.get_in_pieces(long.address(), Extras::default(), |_| Ok(()));
    let refused = refused.await.expect_err("it is too long");
    assert!(matches!(
        refused,
        NotTaken::Unanswered(Unanswered::TooLarge(100))
    ));
    let short = serving(200, vec![0; 100]).await;
    let full = |_: &[u8]| Err(io::ErrorKind::StorageFull.into());
    let refused = client.get_in_pieces(short.address(), Extras::default(), full);
    assert!(matches!(refused.await, Err(NotTaken::Taker(_))));
}
