use std::env;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode};

use mel_audio::{AudioRenderer, PianoAudioRenderer, RenderConfig};
use mel_melx::MelxPackage;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    let command = args.first().map(String::as_str).ok_or_else(usage)?;
    match command {
        "check" | "ast" | "ir" | "performance" => developer_command(command, &args),
        "build" => build_command(&args),
        "inspect" => inspect_command(&args),
        "export" => export_command(&args),
        "render" => render_command(&args),
        "play" => play_command(&args),
        "run" => run_source_command(&args),
        _ => Err(usage()),
    }
}

fn developer_command(command: &str, args: &[String]) -> Result<(), String> {
    let file = one_path(args)?;
    let source = read_source(file)?;
    let name = file.to_string_lossy();
    match command {
        "check" => {
            mel_cli::structural_ir(&name, &source).map_err(diagnostics)?;
            println!("{}: OK", file.display());
        }
        "ast" => println!(
            "{:#?}",
            mel_cli::parse_source(&name, &source).map_err(diagnostics)?
        ),
        "ir" => println!(
            "{:#?}",
            mel_cli::structural_ir(&name, &source).map_err(diagnostics)?
        ),
        "performance" => println!(
            "{:#?}",
            mel_cli::performance_ir(&name, &source).map_err(diagnostics)?
        ),
        _ => unreachable!(),
    }
    Ok(())
}

fn build_command(args: &[String]) -> Result<(), String> {
    let source_path = one_path(args)?;
    let package = compile_source(source_path)?;
    let output = source_path.with_extension("melx");
    package.write_to_path(&output)?;
    println!("wrote {}", output.display());
    Ok(())
}

fn inspect_command(args: &[String]) -> Result<(), String> {
    let path = one_path(args)?;
    let package = MelxPackage::read_from_path(path)?;
    print!("{}", package.inspect_text());
    Ok(())
}

fn export_command(args: &[String]) -> Result<(), String> {
    if args.len() != 4 || args[2] != "--midi" {
        return Err(usage());
    }
    let input = Path::new(&args[1]);
    let output = Path::new(&args[3]);
    let package = load_or_compile(input)?;
    let bytes = mel_midi::encode(&package.to_timeline()?)?;
    fs::write(output, bytes).map_err(|error| format!("{}: {error}", output.display()))?;
    println!("exported MIDI to {}", output.display());
    Ok(())
}

fn render_command(args: &[String]) -> Result<(), String> {
    if args.len() != 4 || args[2] != "--wav" {
        return Err(usage());
    }
    let input = Path::new(&args[1]);
    let output = Path::new(&args[3]);
    if !output
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
    {
        return Err("audio output path must have a .wav extension".into());
    }
    let package = load_or_compile(input)?;
    let performance = package.to_performance()?;
    let buffer = PianoAudioRenderer.render(&performance, RenderConfig::default())?;
    mel_audio::write_wav(output, &buffer)?;
    println!(
        "rendered WAV to {} ({} Hz, {} channel, {} frames, {:.3} seconds)",
        output.display(),
        buffer.sample_rate,
        buffer.channels,
        buffer.frame_count(),
        buffer.duration_seconds()
    );
    Ok(())
}

fn play_command(args: &[String]) -> Result<(), String> {
    let path = one_path(args)?;
    let package = MelxPackage::read_from_path(path)?;
    println!("MELX loaded successfully.");
    play_timeline(&package, path)
}

fn run_source_command(args: &[String]) -> Result<(), String> {
    let path = one_path(args)?;
    let package = compile_source(path)?;
    println!("Source compiled successfully.");
    play_timeline(&package, path)
}

fn play_timeline(package: &MelxPackage, origin: &Path) -> Result<(), String> {
    let bytes = mel_midi::encode(&package.to_timeline()?)?;
    let stem = origin
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("score");
    let temporary = env::temp_dir().join(format!("mel-{stem}-{}.mid", std::process::id()));
    fs::write(&temporary, bytes).map_err(|error| format!("{}: {error}", temporary.display()))?;
    if let Err(error) = open_midi(&temporary) {
        println!("Warning: no supported system MIDI player was found: {error}");
        println!(
            "The MIDI playback file was retained at {}",
            temporary.display()
        );
        println!(
            "Use `mel export {} --midi output.mid` to export explicitly.",
            origin.display()
        );
    }
    Ok(())
}

fn load_or_compile(path: &Path) -> Result<MelxPackage, String> {
    if path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("melx"))
    {
        MelxPackage::read_from_path(path)
    } else {
        compile_source(path)
    }
}

fn compile_source(path: &Path) -> Result<MelxPackage, String> {
    let source = read_source(path)?;
    let title = path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("Untitled");
    mel_cli::executable(&path.to_string_lossy(), title, &source)
}

fn read_source(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn one_path(args: &[String]) -> Result<&Path, String> {
    if args.len() == 2 {
        Ok(Path::new(&args[1]))
    } else {
        Err(usage())
    }
}

fn diagnostics(errors: Vec<mel_diagnostics::Diagnostic>) -> String {
    errors
        .into_iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>()
        .join("\n")
}

fn usage() -> String {
    "usage:\n  mel <check|ast|ir|performance|build|run> <file.mel>\n  mel <inspect|play> <file.melx>\n  mel export <file.mel|file.melx> --midi <output.mid>\n  mel render <file.mel|file.melx> --wav <output.wav>".into()
}

fn open_midi(path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &path.to_string_lossy()])
            .spawn()
            .map_err(|error| error.to_string())?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(path)
            .spawn()
            .map_err(|error| error.to_string())?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}
