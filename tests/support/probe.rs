use std::env;
use std::fs;
use std::io::{self, Read};

fn main() {
    if let Some(output) = env::var_os("CART_TEST_TERMINAL_CAPTURE") {
        let args: Vec<_> = env::args().skip(1).collect();
        if args.iter().any(|arg| arg == "-NonInteractive") {
            println!("7.2.0\nFullLanguage\nRemoteSigned\nC:\\profile.ps1");
        } else {
            let cwd = env::current_dir().unwrap();
            let capture = format!(
                "{}\n{}\n{}\n{}\n{}",
                cwd.display(),
                env::var("JAVA_HOME").unwrap(),
                env::var("JDK_HOME").unwrap(),
                env::var("PATH").unwrap(),
                args.join("\n")
            );
            let output = std::path::PathBuf::from(output);
            let temporary = output.with_extension("tmp");
            fs::write(&temporary, capture).unwrap();
            fs::rename(temporary, output).unwrap();
        }
        return;
    }
    if let (Some(argument), Ok(version)) = (
        env::args().nth(1),
        fs::read_to_string(env::current_exe().unwrap().with_extension("version")),
    ) {
        match argument.as_str() {
            "--version" => println!("{}", version.trim()),
            "version" if env::var("GOTOOLCHAIN").as_deref() == Ok("local") => {
                eprintln!("{}", version.trim())
            }
            _ => std::process::exit(1),
        }
        return;
    }
    println!("cwd={}", env::current_dir().unwrap().display());
    for name in ["JAVA_HOME", "JDK_HOME", "PATH"] {
        println!("{name}={}", env::var(name).unwrap());
    }
    if let Ok(home) = env::var("COMPILER_HOME") {
        println!("COMPILER_HOME={home}");
    }
    let path = env::var_os("PATH").unwrap();
    println!(
        "first_path={}",
        env::split_paths(&path).next().unwrap().display()
    );
    for arg in env::args().skip(1) {
        println!("arg={arg}");
    }
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();
    println!("stdin={input}");
    eprintln!("probe stderr");
    std::process::exit(513);
}
