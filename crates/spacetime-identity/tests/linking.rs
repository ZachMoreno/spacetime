//! Two devices becoming one person, over loopback QUIC.

use spacetime_identity::{Asked, Identity, Joining, LinkCode, Linking};
use std::path::Path;
use tempfile::{TempDir, tempdir};

async fn meet(old: &Identity, new: &Path) -> (Asked, Linking) {
    let joining = Joining::open(new, "phone", true).await.unwrap();
    // As typed by a person.
    let code: LinkCode = joining.code().to_string().to_lowercase().parse().unwrap();
    let addr = joining.addr().await.unwrap();
    let (asked, linking) = tokio::join!(joining.wait(), Linking::find_local(old, &code, addr));
    (asked.unwrap(), linking.unwrap())
}

fn laptop() -> (TempDir, Identity) {
    let dir = tempdir().unwrap();
    let (laptop, _) = Identity::create(dir.path(), "laptop").unwrap();
    (dir, laptop)
}

#[tokio::test]
async fn a_linked_device_is_the_same_person() {
    let ((_a, mut laptop), b, c) = (laptop(), tempdir().unwrap(), tempdir().unwrap());
    let (asked, linking) = meet(&laptop, b.path()).await;
    assert_eq!(asked.digits(), linking.digits());
    assert_eq!(linking.device_name(), "phone");
    let (phone, confirmed) = tokio::join!(asked.accept(), linking.confirm(&mut laptop));
    confirmed.unwrap();
    let mut phone = phone.unwrap();
    assert!(phone.person() == laptop.person());
    assert_ne!(phone.device(), laptop.device());
    assert_eq!(phone.list(), laptop.list());
    assert_eq!(laptop.devices().len(), 2);

    // Kept on both, and the new one can link others and remove the first.
    let kept = Identity::load(b.path()).unwrap().unwrap();
    assert_eq!(kept.list(), phone.list());
    assert!(Joining::open(b.path(), "phone", true).await.is_err());
    let (asked, linking) = meet(&phone, c.path()).await;
    let (tablet, confirmed) = tokio::join!(asked.accept(), linking.confirm(&mut phone));
    confirmed.unwrap();
    phone.remove(laptop.device()).unwrap();
    laptop.merge(phone.list()).unwrap();
    assert!(!laptop.is_current());
    let mut tablet = tablet.unwrap();
    tablet.merge(phone.list()).unwrap();
    assert_eq!(tablet.devices(), phone.devices());
    assert_eq!(tablet.devices().len(), 2);
}

#[tokio::test]
async fn either_side_can_say_the_digits_do_not_match() {
    let ((_a, mut laptop), b) = (laptop(), tempdir().unwrap());
    let (asked, linking) = meet(&laptop, b.path()).await;
    let (joined, ()) = tokio::join!(asked.accept(), linking.refuse());
    assert!(joined.unwrap_err().to_string().contains("match"));

    let (asked, linking) = meet(&laptop, b.path()).await;
    let ((), confirmed) = tokio::join!(asked.refuse(), linking.confirm(&mut laptop));
    assert!(confirmed.unwrap_err().to_string().contains("match"));

    assert!(Identity::load(b.path()).unwrap().is_none());
    assert_eq!(laptop.devices().len(), 1);
}

#[tokio::test]
async fn a_wrong_code_gets_nowhere() {
    let ((_a, laptop), b) = (laptop(), tempdir().unwrap());
    let joining = Joining::open(b.path(), "phone", true).await.unwrap();
    let addr = joining.addr().await.unwrap();
    let right = joining.code().clone();
    let wrong: LinkCode = "0000-0000-0000".parse().unwrap();
    let old = async {
        // Even knowing where the device is.
        let refused = Linking::find_local(&laptop, &wrong, addr.clone()).await;
        assert!(refused.is_err());
        Linking::find_local(&laptop, &right, addr).await
    };
    let (asked, linking) = tokio::join!(joining.wait(), old);
    assert_eq!(asked.unwrap().digits(), linking.unwrap().digits());
}

/// Uses the public network, to find a device by its code alone.
#[tokio::test]
#[ignore]
async fn a_code_is_enough_over_the_internet() {
    let ((_a, mut laptop), b) = (laptop(), tempdir().unwrap());
    let joining = Joining::open(b.path(), "phone", false).await.unwrap();
    joining.addr().await.unwrap();
    let code = joining.code().clone();
    let (asked, linking) = tokio::join!(joining.wait(), Linking::find(&laptop, &code));
    let (asked, linking) = (asked.unwrap(), linking.unwrap());
    assert_eq!(asked.digits(), linking.digits());
    let (phone, confirmed) = tokio::join!(asked.accept(), linking.confirm(&mut laptop));
    confirmed.unwrap();
    assert!(phone.unwrap().person() == laptop.person());
}
