use std::env;
use std::fs;
use std::io::{self, Read};

fn main() {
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
