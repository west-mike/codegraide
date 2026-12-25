#![allow(dead_code)]
use std::io::{self, Write, StdoutLock as Lock};
struct Output<W>(W);
impl<W: Write> Output<W> {
    fn new(writer: W) -> Self { Self(writer) }
    fn line(&mut self) -> u8 { 3 }
}
type Terminal<'a> = Output<io::StdoutLock<'a>>;
type Renamed<'a> = Output<Lock<'a>>;
fn emit(terminal: &mut Terminal<'_>) -> u8 {
    terminal.line() // @call named-writer-member | terminal.line | inferred | corpus@bin::Output::line
}
fn qualified(terminal: &mut Terminal<'_>) -> u8 {
    Terminal::line(terminal) // @call named-writer-qualified | Terminal::line | inferred | corpus@bin::Output::line
}
fn renamed(terminal: &mut Renamed<'_>) -> u8 {
    terminal.line() // @call renamed-writer-argument | terminal.line | inferred | corpus@bin::Output::line
}
fn main() {
    let mut terminal = Terminal::new(io::stdout().lock()); // @call named-writer-constructor | Terminal::new | inferred | corpus@bin::Output::new
    assert_eq!(emit(&mut terminal), 3);
    assert_eq!(qualified(&mut terminal), 3);
    assert_eq!(renamed(&mut terminal), 3);
}
