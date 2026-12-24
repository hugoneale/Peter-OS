//! Needs a mail server on this computer, so it is run by hand. It says how long
//! each thing takes, and checks that new email arrives without being asked for.

use companion_core::vault::Vault;
use companion_mail::{Account, Answer, Apps, Ask, Post, Safety, Secret, Server};
use std::time::{Duration, Instant};

fn account() -> Account {
    let server = |port| Server { host: "mail.test".into(), port, safety: Safety::Always, user: "jean@mail.test".into() };
    Account { label: "Test".into(), address: "jean@mail.test".into(), name: "Jean".into(), ending: String::new(), incoming: server(2993), outgoing: server(1465), secret: Secret::Password("rose-garden".into()) }
}

fn wait<T>(post: &Post, what: &str, seconds: u64, pick: impl Fn(Answer) -> Option<T>) -> T {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        match post.answer() {
            Some(Answer::Trouble(trouble)) => panic!("{what}: {trouble:?}"),
            Some(answer) => {
                if let Some(found) = pick(answer) {
                    println!("{what}: {} ms", start.elapsed().as_millis());
                    return found;
                }
            }
            None => std::thread::sleep(Duration::from_millis(1)),
        }
    }
    panic!("{what} never came");
}

#[test]
#[ignore]
fn email_is_quick_and_arrives_by_itself() {
    let folder = tempfile::tempdir().unwrap();
    let vault = Vault::open(folder.path());
    let list = |remembered: bool| move |answer| if let Answer::List(page) = answer { (page.remembered == remembered).then_some(page) } else { None };
    let inbox = || Ask::List { folder: "INBOX".into(), page: 0, search: None };
    let message = |answer| if let Answer::Message { message, .. } = answer { Some(message) } else { None };

    let post = Post::open(account(), Apps::default(), vault.drawer("jean"), || {});
    post.ask(inbox());
    let page = wait(&post, "first time, signing in and the list", 20, list(false));
    let place = page.place.clone();
    post.ask(Ask::Read { place: place.clone(), uid: page.glances[0].uid });
    wait(&post, "an email that was not fetched yet", 20, message);
    std::thread::sleep(Duration::from_secs(4));
    post.ask(Ask::Read { place: place.clone(), uid: page.glances[5].uid });
    wait(&post, "an email that was fetched ahead", 20, message);
    post.ask(inbox());
    wait(&post, "checking again", 20, list(false));

    println!("sending one from somewhere else");
    let sent = std::process::Command::new("sh").arg("-c").arg("printf 'From: Tom <tom@x.test>\\nSubject: Hello\\n\\nHi' | /usr/lib/dovecot/dovecot-lda -c /tmp/mailtest/dovecot.conf -d jean@mail.test").status().unwrap();
    assert!(sent.success());
    wait(&post, "noticed", 20, |answer| if let Answer::New { arrived: true, .. } = answer { Some(()) } else { None });
    drop(post);

    let post = Post::open(account(), Apps::default(), vault.drawer("jean"), || {});
    post.ask(inbox());
    wait(&post, "coming back, the list from last time", 20, list(true));
    wait(&post, "coming back, the newest list", 20, list(false));
}
