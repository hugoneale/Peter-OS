//! Turns words into numbers that stand for what they mean, so that "energy
//! bill" finds a letter that only says "electricity". The word list is from
//! wink-embeddings (MIT licence, made from GloVe; see `data/NOTICE`).

use std::{collections::HashMap, sync::LazyLock};

const SIZE: usize = 100;
static NUMBERS: &[u8] = include_bytes!("../data/words.bin");
/// The commonest word is first.
static WORDS: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| include_str!("../data/words.txt").lines().enumerate().map(|(at, word)| (word, at)).collect());

/// A hundred small numbers. Empty when no word was known.
pub type Meaning = Vec<i8>;

pub fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'').map(|word| word.trim_matches('\'').trim_end_matches("'s").to_lowercase()).filter(|word| !word.is_empty())
}

fn place(word: &str) -> Option<usize> {
    WORDS.get(word).or_else(|| WORDS.get(word.strip_suffix('s')?)).copied()
}

pub fn is_word(word: &str) -> bool {
    place(word).is_some()
}

/// The commonest word that will do.
pub fn commonest(will_do: impl Fn(&str) -> bool) -> Option<String> {
    include_str!("../data/words.txt").lines().find(|word| will_do(word)).map(str::to_owned)
}

/// From nearly 0 for "the" to 1 for a word that is seldom used.
pub fn weight(word: &str) -> f32 {
    place(word).map_or(1.0, |rank| rank as f32 / (rank as f32 + 400.0))
}

pub fn meaning(text: &str) -> Meaning {
    let mut sum = [0.0_f32; SIZE];
    for word in words(text) {
        let Some(at) = place(&word) else { continue };
        let weight = weight(&word);
        let numbers = &NUMBERS[at * SIZE..][..SIZE];
        let length = numbers.iter().map(|n| f32::from(n.cast_signed()).powi(2)).sum::<f32>().sqrt().max(1.0);
        sum.iter_mut().zip(numbers).for_each(|(sum, n)| *sum += f32::from(n.cast_signed()) / length * weight);
    }
    let largest = sum.iter().fold(0.0_f32, |most, n| most.max(n.abs()));
    if largest < 1e-6 { Vec::new() } else { sum.iter().map(|n| (n / largest * 127.0).round() as i8).collect() }
}

/// 1 means the same, 0 means nothing in common.
pub fn likeness(a: &[i8], b: &[i8]) -> f32 {
    let dot = |a: &[i8], b: &[i8]| a.iter().zip(b).map(|(a, b)| i32::from(*a) * i32::from(*b)).sum::<i32>() as f32;
    let size = (dot(a, a) * dot(b, b)).sqrt();
    if size < 1.0 { 0.0 } else { dot(a, b) / size }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_with_the_same_sense_are_close() {
        let near = |a: &str, b: &str| likeness(&meaning(a), &meaning(b));
        assert!(near("energy bill", "Your electricity and gas statement") > near("energy bill", "Happy birthday to my lovely sister") + 0.2);
        assert!(near("doctor's appointment", "hospital clinic visit on Tuesday") > near("doctor's appointment", "recipe for lemon cake") + 0.2);
        assert!(meaning("zzxxq 12").is_empty());
    }
}
