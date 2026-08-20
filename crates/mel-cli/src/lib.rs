use mel_ast::Program;
use mel_diagnostics::Diagnostic;
use mel_instrument::{PerformanceProject, Timeline};
use mel_ir::MusicProject;
use mel_melx::MelxPackage;

pub fn parse_source(file: &str, source: &str) -> Result<Program, Vec<Diagnostic>> {
    let tokens = mel_lexer::lex(file, source)?;
    mel_parser::parse(file, tokens)
}
pub fn structural_ir(file: &str, source: &str) -> Result<MusicProject, Vec<Diagnostic>> {
    let ast = parse_source(file, source)?;
    mel_semantic::analyze(file, &ast)
}
pub fn performance_ir(file: &str, source: &str) -> Result<PerformanceProject, Vec<Diagnostic>> {
    let ir = structural_ir(file, source)?;
    mel_instrument::realize_project(file, &ir)
}
pub fn timeline(file: &str, source: &str) -> Result<Timeline, Vec<Diagnostic>> {
    performance_ir(file, source).map(|p| mel_instrument::lower_timeline(&p))
}

pub fn executable(file: &str, title: &str, source: &str) -> Result<MelxPackage, String> {
    let score = structural_ir(file, source).map_err(format_diagnostics)?;
    let performance = mel_instrument::realize_project(file, &score).map_err(format_diagnostics)?;
    MelxPackage::from_compilation(title, &score, &performance)
}

fn format_diagnostics(errors: Vec<Diagnostic>) -> String {
    errors
        .into_iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}
