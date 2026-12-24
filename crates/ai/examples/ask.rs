//! Tries a real AI service without the rest of the program. The key is read from
//! a file, so it never appears in a command:
//! `cargo run -p companion_ai --example ask -- groq KEY_FILE "A question"`

use companion_ai::{Conversation, Services, ask, models};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [id, file, question] = &args[..] else { panic!("give a service, a key file and a question") };
    let services = Services::default();
    let service = services.list.iter().find(|service| service.id == *id).expect("no such service");
    let key = std::fs::read_to_string(file).expect("no key file");
    println!("models: {:?}", models(service, key.trim()));
    let mut said = Conversation::default();
    said.person(question);
    let started = std::time::Instant::now();
    match ask(service, key.trim(), "Answer in one short sentence of plain British English.", &said, &Default::default()) {
        Ok(reply) => println!("{:?}: {:?} {:?}", started.elapsed(), reply.text, reply.calls),
        Err(problem) => println!("{}", problem.words(&service.name)),
    }
}
