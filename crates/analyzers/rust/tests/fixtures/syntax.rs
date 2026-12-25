//! Example crate.
use std::{collections::{HashMap, HashSet as Set}, fmt::{self, Display}};
use crate::util::*;
pub mod util;
#[path = "alternate.rs"]
mod alternate;
/// Data owned by a worker.
pub struct Worker<T> { value: T }
pub enum Mode { Fast, Slow }
pub union Bits { integer: u32, float: f32 }
pub type Count = usize;
pub trait Run { fn run(&self) -> usize; }
impl<T> Worker<T> {
    /// Execute written branches.
    pub async fn work(&self, values: &[usize]) -> Result<usize, ()> {
        let nested = |value: usize| { if value > 2 { value } else { 0 } };
        for value in values {
            if *value > 0 && *value < 10 { self.helper(); }
            else if *value == 10 { nested(*value); }
        }
        let mode = Mode::Fast;
        match mode { Mode::Fast if values.len() > 0 => helper()?, _ => () }
        Ok(0)
    }
    fn helper(&self) {}
}
impl Run for Worker<usize> { fn run(&self) -> usize { 0 } }
fn helper() -> Result<(), ()> { Ok(()) }
macro_rules! hidden { () => { fn generated() { if true {} } } }
fn macros() { hidden!(); }
fn configured() { #[cfg(feature = "x")] if true {} }
