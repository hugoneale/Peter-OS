//! Signs in to a real mail server on this computer, and sends, reads, moves and
//! deletes. It needs that server, so it only runs when asked:
//! `COMPANION_TEST_MAIL=1 cargo test -p companion_mail -- --ignored`

use companion_mail::*;
use std::time::{Duration, Instant};

fn account(address: &str, password: &str, upgraded: bool) -> Account {
    let host = address.split('@').nth(1).unwrap();
    let server = |port, safety| Server { host: host.into(), port, safety, user: address.into() };
    let (incoming, outgoing) = if upgraded {
        (server(1143, Safety::Upgraded), server(1587, Safety::Upgraded))
    } else {
        (server(1993, Safety::Always), server(1465, Safety::Always))
    };
    let name = address.split('@').next().unwrap().to_uppercase();
    Account { label: host.into(), address: address.into(), name, ending: String::new(), incoming, outgoing, secret: Secret::Password(password.into()) }
}

fn wait<T>(post: &Post, mut wanted: impl FnMut(Answer) -> Option<T>) -> T {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        match post.answer() {
            Some(Answer::Trouble(trouble) | Answer::NotSent(trouble)) => panic!("{trouble:?}"),
            Some(answer) => {
                if let Some(found) = wanted(answer) {
                    return found;
                }
            }
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    panic!("no answer");
}

fn list(post: &Post, folder: &str, page: u32, search: Option<&str>) -> Page {
    post.ask(Ask::List { folder: folder.into(), page, search: search.map(str::to_owned) });
    wait(post, |answer| if let Answer::List(page) = answer { Some(page) } else { None })
}

fn changed(post: &Post) {
    wait(post, |answer| matches!(answer, Answer::Changed).then_some(()));
}

fn read(post: &Post, place: &Place, uid: u32) -> Message {
    post.ask(Ask::Read { place: place.clone(), uid });
    wait(post, |answer| if let Answer::Message { message, .. } = answer && !message.partly { Some(*message) } else { None })
}

#[test]
#[ignore]
fn a_whole_conversation() {
    let apps = Apps::default();
    let jean = account("jean@mail.test", "rose-garden", false);
    let bob = account("bob@post.test", "blue boat", true);
    assert_eq!(check(Account { secret: Secret::Password("wrong".into()), ..jean.clone() }, &apps), Err(Trouble::Refused));
    let closed = Account { incoming: Server { port: 1, ..jean.incoming.clone() }, ..jean.clone() };
    assert!(matches!(check(closed, &apps), Err(Trouble::Offline(_))));
    // The right server under a name it can't prove is refused.
    let pretend = Account { incoming: Server { host: "localhost".into(), ..jean.incoming.clone() }, ..jean.clone() };
    assert!(matches!(check(pretend, &apps), Err(Trouble::NotPrivate(_))));
    assert_eq!(check(jean.clone(), &apps).unwrap(), jean);
    assert_eq!(check(bob.clone(), &apps).unwrap(), bob);

    let from_jean = Post::open(jean.clone(), apps.clone(), None, || {});
    let from_bob = Post::open(bob.clone(), apps.clone(), None, || {});
    from_jean.ask(Ask::Folders);
    let folders = wait(&from_jean, |answer| if let Answer::Folders(all) = answer { Some(all) } else { None });
    let kinds: Vec<Folder> = folders.iter().map(|folder| folder.kind).collect();
    assert_eq!(kinds, [Folder::Inbox, Folder::Sent, Folder::Drafts, Folder::Spam, Folder::Bin]);
    let name = |kind| folders.iter().find(|folder| folder.kind == kind).unwrap().name.clone();
    let start = list(&from_bob, "INBOX", 0, None).total;

    // Jean writes to Bob, with a file and a hidden copy to herself.
    let mut draft = Draft { to: "Bob <bob@post.test>".into(), bcc: "jean@mail.test".into(), subject: "Café on Sunday £5?".into(), body: "Dear Bob,\n\nShall we have tea?\n\nJean".into(), ..Draft::new(&jean) };
    draft.files.push(Attachment::Inside { name: "Garden plan.pdf".into(), kind: "application/pdf".into(), bytes: vec![7; 300_000] });
    from_jean.ask(Ask::Send(Box::new(draft)));
    wait(&from_jean, |answer| matches!(answer, Answer::Sent).then_some(()));
    let inbox = list(&from_bob, "INBOX", 0, None);
    assert_eq!(inbox.total, start + 1);
    let glance = &inbox.glances[0];
    assert_eq!((glance.subject.as_str(), glance.from.name.as_str(), glance.new, glance.files), ("Café on Sunday £5?", "JEAN", true, true));
    assert!(count_new(&bob, &apps).unwrap().0 >= 1);
    let message = read(&from_bob, &inbox.place, glance.uid);
    assert_eq!(message.files[0].bytes, vec![7; 300_000]);
    assert!(message.text().contains("Shall we have tea?"));
    assert!(!list(&from_bob, "INBOX", 0, None).glances[0].new);
    // One copy in Sent, and only one.
    let sent = list(&from_jean, &name(Folder::Sent), 0, None);
    assert_eq!(sent.glances.iter().filter(|glance| glance.subject.starts_with("Café")).count() as u32, sent.total);

    // Bob answers, and it is marked as answered.
    let mut answer = Draft::reply(&message, &bob, false);
    answer.body = "Yes please.".to_owned() + &answer.body;
    answer.place = Some((inbox.place.clone(), glance.uid));
    from_bob.ask(Ask::Send(Box::new(answer)));
    wait(&from_bob, |answer| matches!(answer, Answer::Sent).then_some(()));
    assert!(list(&from_bob, "INBOX", 0, None).glances[0].answered);
    let back = list(&from_jean, "INBOX", 0, None);
    assert_eq!(back.glances[0].subject, "Re: Café on Sunday £5?");

    // Finding, moving, putting back, and deleting for good.
    let found = list(&from_jean, "INBOX", 0, Some("café"));
    assert!(!found.glances.is_empty());
    assert!(list(&from_jean, "INBOX", 0, Some("zebra\" \r\nA1 LOGOUT")).glances.is_empty());
    let (uid, id) = (back.glances[0].uid, read(&from_jean, &back.place, back.glances[0].uid).id);
    from_jean.ask(Ask::Move { place: back.place.clone(), uid, to: name(Folder::Bin) });
    changed(&from_jean);
    assert_eq!(list(&from_jean, "INBOX", 0, None).total, back.total - 1);
    from_jean.ask(Ask::PutBack { from: name(Folder::Bin), to: "INBOX".into(), id });
    changed(&from_jean);
    let again = list(&from_jean, "INBOX", 0, None);
    assert_eq!(again.total, back.total);
    let uid = again.glances[0].uid;
    from_jean.ask(Ask::Mark { place: again.place.clone(), uid, new: true });
    changed(&from_jean);
    from_jean.ask(Ask::Erase { place: again.place.clone(), uid });
    changed(&from_jean);
    assert_eq!(list(&from_jean, "INBOX", 0, None).total, back.total - 1);
    // Numbers from another time never point at the wrong email.
    from_jean.ask(Ask::Erase { place: Place { stamp: 1, ..again.place }, uid: 1 });
    let refused = loop {
        match from_jean.answer() {
            Some(Answer::Trouble(trouble)) => break trouble,
            Some(Answer::Changed) => panic!("it deleted something"),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    assert_eq!(refused, Trouble::Gone);

    from_jean.ask(Ask::Make("Café & friends".into()));
    let folders = wait(&from_jean, |answer| if let Answer::Folders(all) = answer { Some(all) } else { None });
    assert!(folders.iter().any(|folder| folder.kind == Folder::Own && folder.label == "Café & friends"), "{folders:?}");

    // An address the company refuses says so, and nothing is lost.
    from_jean.ask(Ask::Send(Box::new(Draft { to: "nobody@post.test".into(), body: "x".into(), ..Draft::new(&jean) })));
    let refused = loop {
        match from_jean.answer() {
            Some(Answer::NotSent(trouble)) => break trouble,
            Some(Answer::Sent) => panic!("it was refused"),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    };
    assert!(refused.words().contains("No such person"), "{}", refused.words());

    // More than one page.
    for number in 0..25 {
        from_bob.ask(Ask::Send(Box::new(Draft { to: "jean@mail.test".into(), subject: format!("Number {number}"), body: "x".into(), ..Draft::new(&bob) })));
    }
    for _ in 0..25 {
        let start = Instant::now();
        while !matches!(from_bob.answer(), Some(Answer::Sent)) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    let first = list(&from_jean, "INBOX", 0, None);
    assert_eq!((first.glances.len(), first.glances[0].subject.as_str()), (20, "Number 24"));
    let second = list(&from_jean, "INBOX", 1, None);
    assert_eq!(second.glances[0].subject, "Number 4");
    assert_eq!(first.pages, first.total.div_ceil(20));
}

/// Needs the same server, and one email or more in Jean's inbox.
#[test]
#[ignore]
fn an_email_with_a_star_is_found_wherever_it_went() {
    let jean = account("jean@mail.test", "rose-garden", false);
    let post = Post::open(jean, Apps::default(), None, || {});
    post.ask(Ask::Folders);
    let folders = wait(&post, |answer| if let Answer::Folders(all) = answer { Some(all) } else { None });
    let bin = folders.iter().find(|folder| folder.kind == Folder::Bin).unwrap().name.clone();
    post.ask(Ask::Make("Starred place".into()));
    wait(&post, |answer| matches!(answer, Answer::Folders(_)).then_some(()));
    let inbox = list(&post, "INBOX", 0, None);
    let (place, uid) = (inbox.place.clone(), inbox.glances[0].uid);
    let id = read(&post, &place, uid).id;
    let find = |place: &Place, uid: u32, have: bool| post.ask(Ask::Find { place: place.clone(), uid, id: id.clone(), have });
    let found = || wait(&post, |answer| match answer {
        Answer::Found { now, now_uid, .. } => Some(Some((now, now_uid))),
        Answer::Missing { .. } => Some(None),
        _ => None,
    });

    // Where it was, nothing more is said than what is in it.
    find(&place, uid, false);
    wait(&post, |answer| match answer {
        Answer::Message { message, .. } => Some(assert_eq!(message.id, id)),
        Answer::Found { .. } | Answer::Missing { .. } => panic!("it had not moved"),
        _ => None,
    });
    // In another folder, it says where before it opens it.
    post.ask(Ask::Move { place: place.clone(), uid, to: "Starred place".into() });
    changed(&post);
    find(&place, uid, false);
    let (now, now_uid) = found().expect("it is in the other folder");
    assert_eq!(now.folder, "Starred place");
    let (there, message) = wait(&post, |answer| if let Answer::Message { place, message, .. } = answer { Some((place, message)) } else { None });
    assert_eq!((there, message.id.as_str()), (now.clone(), id.as_str()));
    find(&place, uid, true);
    assert_eq!(found(), Some((now.clone(), now_uid)));
    // From a folder that never was, and from its number alone.
    find(&Place { folder: "Gone away".into(), stamp: 0 }, 7, true);
    assert_eq!(found(), Some((now.clone(), now_uid)));
    // In the Bin it counts as deleted, and it can be put back.
    post.ask(Ask::Move { place: now.clone(), uid: now_uid, to: bin.clone() });
    changed(&post);
    find(&now, now_uid, false);
    assert_eq!(found(), None);
    post.ask(Ask::PutBack { from: bin, to: "INBOX".into(), id: id.clone() });
    changed(&post);
    find(&now, now_uid, true);
    assert_eq!(found().unwrap().0.folder, "INBOX");
}
