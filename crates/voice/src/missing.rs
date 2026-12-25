//! Used where the realistic voice is not available yet.

use crate::Heard;
use std::path::PathBuf;

pub struct Speech;

impl Speech {
    pub const POSSIBLE: bool = false;
    pub fn new(_: PathBuf) -> Self {
        Self
    }
    pub fn is_ready(&self) -> bool {
        false
    }
    pub fn is_possible(&self) -> bool {
        false
    }
    pub fn say(&self, _: &str, _: &str, _: i32) {}
    pub fn warm(&self) {}
    pub fn stop(&self) {}
    pub fn is_speaking(&self) -> bool {
        false
    }
    pub fn level(&self) -> f32 {
        0.0
    }
    pub fn listen(&mut self, _: impl Fn() + Send + 'static) {}
    pub fn stop_listening(&mut self) {}
    pub fn heard(&self) -> Option<Heard> {
        None
    }
}
